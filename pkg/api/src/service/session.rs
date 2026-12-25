//! Logging in and out.

use super::new_secret;
use crate::app::App;
use crate::context::{Caller, Ctx, Principal};
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::{Error, Result};
use crate::model::{Session, SessionId, UserId};
use crate::{password, repo};
use anyhow::anyhow;
use chrono::{TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const PREFIX: &str = "am_ss_";

/// How long a session lasts after its last use, unless the setting says otherwise.
const EXPIRY: TimeDelta = TimeDelta::hours(24);
const EXPIRY_SETTING: &str = "session.expiry_ms";
/// 100 years
const MAX_EXPIRY_MS: i64 = 100 * 365 * 24 * 60 * 60 * 1000;
/// How far a session's expiry has to move before we write it down.
const EXPIRY_STEP: TimeDelta = TimeDelta::minutes(1);

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSession {
    pub email: String,
    pub password: String,
}

/// What logging in gives you.
#[derive(Debug, Serialize, ToSchema)]
pub struct NewSession {
    /// Send this as `Authorization: Bearer`.
    pub token: String,
}

/// Ends the session that asks.
pub async fn log_out(ctx: &mut Ctx) -> Result<()> {
    let id = ctx.session_id().ok_or(Error::NotForApiKeys)?;
    let (txn, ctx) = ctx.write_app().await?;
    repo::session::delete(id, &txn, ctx).await?;
    txn.commit().await?;
    Ok(())
}

/// Ends all of a user's sessions, except the one that asks, if that's one of them and `keep_this`.
pub(super) async fn end_all(
    user_id: UserId,
    keep_this: bool,
    txn: &AppWriteTxn<'_>,
    ctx: &Ctx,
) -> Result<()> {
    let keep = ctx.session_id().filter(|_| keep_this);
    repo::session::delete_for_user(user_id, keep, txn, ctx).await
}

/// Weird: this is how somebody becomes known.
pub async fn log_in(input: CreateSession, app: &App) -> Result<NewSession> {
    let email = input.email.trim();
    let find = async || {
        let txn = app.weird_read_app().await?;
        repo::user_password::find_by_email(email, &txn).await
    };
    let known = find().await?;
    let hash = known.as_ref().map(|p| p.bcrypt_hash.clone());
    let ok = password::verify(input.password, hash).await?;
    let known = known.filter(|_| ok).ok_or(Error::WrongLogin)?;

    let txn = app.weird_write_app().await?;
    // Checking took a while: the password may have changed, or the user may be gone
    let now = repo::user_password::find_by_email(email, &txn).await?;
    now.filter(|now| now.user_id == known.user_id && now.bcrypt_hash == known.bcrypt_hash)
        .ok_or(Error::WrongLogin)?;
    let session = start(known.user_id, &txn, app).await?;
    txn.commit().await?;
    Ok(session)
}

/// Weird: this logs in whomever it's told to. Check their password first.
pub(super) async fn start(user_id: UserId, txn: &AppWriteTxn<'_>, app: &App) -> Result<NewSession> {
    let now = Utc::now();
    repo::session::delete_expired(now, txn).await?;
    let session = Session {
        id: SessionId::new(),
        token: new_secret(PREFIX),
        user_id,
        created_at: now,
        expires_at: now + expiry(txn, app).await?,
    };
    repo::session::create(&session, txn).await?;
    let token = session.token;
    Ok(NewSession { token })
}

/// Weird: `Ctx::from_request` calls this to find out who is asking. Puts off the session's expiry.
pub async fn authenticate(token: &str, app: &App) -> Result<Caller> {
    let txn = app.weird_read_app().await?;
    let found = repo::session::find_by_token(token, &txn).await?;
    let now = Utc::now();
    let (session, permission) = found
        .filter(|(session, _)| session.expires_at > now)
        .ok_or(Error::WrongToken)?;

    let expires_at = now + expiry(&txn, app).await?;
    drop(txn);
    // Later, or if the setting has changed, sooner
    if (expires_at - session.expires_at).abs() >= EXPIRY_STEP {
        let txn = app.weird_write_app().await?;
        repo::session::set_expiry(session.id, expires_at, &txn).await?;
        txn.commit().await?;
    }
    Ok(Caller {
        principal: Principal::User(session.user_id),
        session_id: Some(session.id),
        permission: permission.implied(),
    })
}

async fn expiry(txn: &AppReadTxn, app: &App) -> Result<TimeDelta> {
    match app.setting::<i64>(EXPIRY_SETTING, txn).await? {
        None => Ok(EXPIRY),
        Some(ms) if (1..=MAX_EXPIRY_MS).contains(&ms) => Ok(TimeDelta::milliseconds(ms)),
        Some(_) => Err(anyhow!("The setting {EXPIRY_SETTING} is out of range").into()),
    }
}
