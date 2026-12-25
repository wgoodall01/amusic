//! Who is asking, and what they may do.
//!
//! A request has `Authorization: Bearer` and either a session token (`am_ss_`), from logging in, or
//! an API key (`am_sk_`). Both are looked up every time, so a change takes effect at once.

use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::http_server::AppState;
use crate::model::{
    ApiKeyId, Permission, PrincipalPermission, Session, SessionId, Setting, User, UserId,
    UserPassword,
};
use anyhow::{Context, Result};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use chrono::{DateTime, TimeDelta, Utc};
use derepo::sqlite::rusqlite::{self, Row, params};
use derepo::sqlite::{Connection, Transaction};
use derepo::{SaveError, SqlValue, save};
use std::str::FromStr;
use std::sync::OnceLock;
use tokio::sync::Semaphore;

/// How long a session lasts after its last use, unless `session.expiry_ms` says otherwise.
const SESSION_EXPIRY: TimeDelta = TimeDelta::hours(24);
/// How far a session's expiry has to move before we write it down.
const SESSION_EXPIRY_STEP: TimeDelta = TimeDelta::minutes(1);

/// Low enough for the slow processor of a NAS.
const BCRYPT_COST: u32 = if cfg!(test) { 4 } else { 10 };
/// bcrypt ignores the rest.
const PASSWORD_MAX_BYTES: usize = 72;
const PASSWORD_MIN_CHARS: usize = 8;

impl Permission {
    pub const ADMIN: Self = Self {
        admin: true,
        read: true,
        write: true,
        play: true,
    };

    /// With everything that admin implies.
    fn implied(self) -> Self {
        if self.admin { Self::ADMIN } else { self }
    }

    fn and(self, other: Self) -> Self {
        Self {
            admin: self.admin && other.admin,
            read: self.read && other.read,
            write: self.write && other.write,
            play: self.play && other.play,
        }
    }

    pub async fn save(self, txn: &Transaction, principal: impl ToString) -> Result<(), SaveError> {
        let row = PrincipalPermission {
            principal: principal.to_string(),
            permission: self,
        };
        save(&row, txn).await
    }
}

/// Who is asking. A handler takes one as an argument.
#[derive(Debug, Clone)]
pub struct Principal {
    pub identity: Identity,
    /// Everything they may do, counting what admin implies and the limits of a key's owner.
    pub permission: Permission,
}

#[derive(Debug, Clone)]
pub enum Identity {
    User { user: User, session_id: SessionId },
    ApiKey { id: ApiKeyId, name: String },
}

impl Principal {
    pub fn require_admin(&self) -> ApiResult<()> {
        if self.permission.admin {
            Ok(())
        } else {
            Err(ApiError::forbidden("Only an admin can do this"))
        }
    }

    /// The user, if they logged in themselves. An API key isn't its owner: it may do less.
    pub fn require_session(&self) -> ApiResult<(&User, SessionId)> {
        match &self.identity {
            Identity::User { user, session_id } => Ok((user, *session_id)),
            Identity::ApiKey { .. } => Err(ApiError::forbidden("An API key can't do this")),
        }
    }
}

/// Middleware that lets nobody in without a session or an API key.
pub async fn authenticate(
    State(db): State<Connection>,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    let token = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok()?.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim().to_string())
        .ok_or_else(|| ApiError::unauthorized("Log in first"))?;
    let principal = db
        .call(move |conn| {
            if token.starts_with("am_sk_") {
                find_api_key(conn, &token)
            } else {
                find_session(conn, &token)
            }
        })
        .await?;
    let principal =
        principal.ok_or_else(|| ApiError::unauthorized("The session or API key isn't valid"))?;
    request.extensions_mut().insert(principal);
    Ok(next.run(request).await)
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> ApiResult<Self> {
        // Missing only if the handler isn't behind the middleware, which is our mistake
        let principal = parts.extensions.get::<Principal>().cloned();
        principal.ok_or_else(|| anyhow::anyhow!("The endpoint isn't behind authenticate").into())
    }
}

/// The permission of a row from the permission table, whose columns have this prefix.
fn permission(row: &Row, prefix: &str) -> rusqlite::Result<Permission> {
    let get = |name: &str| row.get(format!("{prefix}{name}").as_str());
    let permission = Permission {
        admin: get("admin")?,
        read: get("read")?,
        write: get("write")?,
        play: get("play")?,
    };
    Ok(permission.implied())
}

fn id<T: FromStr>(row: &Row, column: &str) -> Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    Ok(row.get::<_, String>(column)?.parse()?)
}

fn find_api_key(conn: &rusqlite::Connection, api_key: &str) -> Result<Option<Principal>> {
    let mut query = conn.prepare_cached(
        "SELECT k.id, k.name, k.owner, p.*,
           o.admin AS owner_admin, o.read AS owner_read, o.write AS owner_write, o.play AS owner_play
         FROM api_key k
         JOIN permission p ON p.principal = k.id
         LEFT JOIN permission o ON o.principal = k.owner
         WHERE k.api_key = ?",
    )?;
    let mut rows = query.query([api_key])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let mut allowed = permission(row, "")?;
    if row.get::<_, Option<String>>("owner")?.is_some() {
        allowed = allowed.and(permission(row, "owner_")?);
    }
    Ok(Some(Principal {
        identity: Identity::ApiKey {
            id: id(row, "id")?,
            name: row.get("name")?,
        },
        permission: allowed,
    }))
}

/// Finds a session that hasn't expired, and puts off when it will.
fn find_session(conn: &rusqlite::Connection, token: &str) -> Result<Option<Principal>> {
    let now = Utc::now();
    let expires_at = now + session_expiry(derepo::sqlite::try_get(SESSION_SETTING.into(), conn)?)?;
    let mut query = conn.prepare_cached(
        "SELECT s.id AS session_id, s.expires_at NOT BETWEEN ?3 AND ?4 AS moved, u.*, p.*
         FROM session s
         JOIN user u ON u.id = s.user_id
         JOIN permission p ON p.principal = u.id
         WHERE s.token = ?1 AND s.expires_at > ?2",
    )?;
    let mut rows = query.query(params![
        token,
        SqlValue::from(now),
        SqlValue::from(expires_at - SESSION_EXPIRY_STEP),
        SqlValue::from(expires_at),
    ])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let session_id: SessionId = id(row, "session_id")?;
    if row.get("moved")? {
        conn.prepare_cached("UPDATE session SET expires_at = ? WHERE id = ?")?
            .execute(params![SqlValue::from(expires_at), session_id.to_string()])?;
    }
    Ok(Some(Principal {
        identity: Identity::User {
            user: User {
                id: id(row, "id")?,
                name: row.get("name")?,
                email: row.get("email")?,
            },
            session_id,
        },
        permission: permission(row, "")?,
    }))
}

const SESSION_SETTING: &str = "session.expiry_ms";

fn session_expiry(setting: Option<Setting>) -> Result<TimeDelta> {
    let Some(setting) = setting else {
        return Ok(SESSION_EXPIRY);
    };
    let ms = setting
        .value
        .as_i64()
        .filter(|ms| (1..=MAX_EXPIRY_MS).contains(ms));
    let ms = ms.with_context(|| format!("The setting {SESSION_SETTING} is invalid"))?;
    Ok(TimeDelta::milliseconds(ms))
}

/// 100 years
const MAX_EXPIRY_MS: i64 = 100 * 365 * 24 * 60 * 60 * 1000;

/// Logs a user in. Returns the token.
pub async fn create_session(txn: &Transaction, user_id: UserId) -> ApiResult<String> {
    let now: DateTime<Utc> = Utc::now();
    txn.call(move |conn| {
        conn.execute(
            "DELETE FROM session WHERE expires_at <= ?",
            [SqlValue::from(now)],
        )
    })
    .await?;
    let setting = <Setting as derepo::Model>::try_get(SESSION_SETTING.into(), txn).await?;
    let session = Session {
        id: SessionId::new(),
        token: db::new_secret("am_ss_"),
        user_id,
        created_at: now,
        expires_at: now + session_expiry(setting)?,
    };
    save(&session, txn).await?;
    Ok(session.token)
}

/// Logs a user out everywhere, except in one session if there's one to keep.
pub async fn delete_sessions(
    txn: &Transaction,
    user_id: UserId,
    keep: Option<SessionId>,
) -> ApiResult<()> {
    let keep = keep.map(|id| id.to_string());
    txn.call(move |conn| {
        conn.execute(
            "DELETE FROM session WHERE user_id = ? AND id IS NOT ?",
            params![user_id.to_string(), keep],
        )
    })
    .await?;
    Ok(())
}

pub async fn save_password(
    txn: &Transaction,
    user_id: UserId,
    bcrypt_hash: String,
) -> Result<(), SaveError> {
    let password = UserPassword {
        user_id,
        bcrypt_hash,
        set_at: Utc::now(),
    };
    save(&password, txn).await
}

/// Hashing is slow on purpose, so only this many at once.
static HASHING: Semaphore = Semaphore::const_new(2);

async fn hashing<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    let _permit = HASHING.acquire().await?;
    Ok(tokio::task::spawn_blocking(work).await?)
}

pub async fn hash_password(password: String) -> ApiResult<String> {
    if password.chars().count() < PASSWORD_MIN_CHARS {
        return Err(ApiError::bad_request(
            "The password needs at least 8 characters",
        ));
    }
    if password.len() > PASSWORD_MAX_BYTES {
        return Err(ApiError::bad_request(
            "The password can't be longer than 72 bytes",
        ));
    }
    Ok(hashing(move || bcrypt::hash(password, BCRYPT_COST)).await??)
}

/// Without a hash the answer is no, but takes as long, so as not to tell which users exist.
pub async fn verify_password(password: String, hash: Option<String>) -> ApiResult<bool> {
    static NOBODY: OnceLock<String> = OnceLock::new();
    let ok = hashing(move || {
        let nobody = || bcrypt::hash("", BCRYPT_COST).expect("the cost is valid");
        let known = hash.as_deref();
        let hash = known.unwrap_or_else(|| NOBODY.get_or_init(nobody));
        let same = bcrypt::verify(&password, hash)?;
        // A longer password can't have been set, but bcrypt would take it for its first 72 bytes
        Ok::<_, bcrypt::BcryptError>(
            same && known.is_some() && password.len() <= PASSWORD_MAX_BYTES,
        )
    });
    Ok(ok.await??)
}
