//! Logging in and out. Admins can end anyone's sessions, and everyone their own.

use super::new_secret;
use crate::app::App;
use crate::config::SessionExpiry;
use crate::context::{Caller, Client, Ctx, Permission, Principal};
use crate::db::AppWriteTxn;
use crate::error::{Error, Result};
use crate::log::note;
use crate::model::{Session, SessionId, UserId, UserState};
use crate::{password, repo};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const PREFIX: &str = "am_ss_";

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

/// Somewhere that a user is logged in, without the token.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionInfo {
    pub id: SessionId,
    pub created_at: DateTime<Utc>,
    /// To the minute.
    pub last_used_at: DateTime<Utc>,
    /// Where it was last used from.
    #[schema(required)]
    pub ip: Option<String>,
    /// The browser that last used it, as it describes itself.
    #[schema(required)]
    pub user_agent: Option<String>,
    /// Whether it's the one that's asking.
    pub is_this: bool,
}

/// A user's sessions, last used first.
pub async fn list(user_id: UserId, ctx: &Ctx) -> Result<Vec<SessionInfo>> {
    ctx.require_permission(&[Permission::Admin]).await?;
    active(user_id, ctx).await
}

/// Ends one of a user's sessions.
pub async fn end(user_id: UserId, id: SessionId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    end_one(user_id, id, ctx).await
}

/// Ends all of a user's sessions.
pub async fn end_all(user_id: UserId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    end_all_of(user_id, &txn, ctx).await?;
    txn.commit().await
}

/// The caller's own sessions, last used first.
pub async fn list_mine(ctx: &Ctx) -> Result<Vec<SessionInfo>> {
    active(ctx.require_user()?, ctx).await
}

/// Ends one of the caller's own sessions.
pub async fn end_mine(id: SessionId, ctx: &mut Ctx) -> Result<()> {
    end_one(ctx.require_user()?, id, ctx).await
}

/// Ends all of the caller's own sessions, including the one that asks.
pub async fn end_all_mine(ctx: &mut Ctx) -> Result<()> {
    let user_id = ctx.require_user()?;
    let (txn, ctx) = ctx.write_app().await?;
    end_all_of(user_id, &txn, ctx).await?;
    txn.commit().await
}

/// Ends the session that asks.
pub async fn log_out(ctx: &mut Ctx) -> Result<()> {
    let id = ctx.session_id().ok_or(Error::NotForApiKeys)?;
    end_mine(id, ctx).await
}

pub(super) async fn end_all_of(user_id: UserId, txn: &AppWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    repo::session::delete_for_user(user_id, txn, ctx).await
}

async fn active(user_id: UserId, ctx: &Ctx) -> Result<Vec<SessionInfo>> {
    let txn = ctx.read_app().await?;
    let mut sessions = repo::session::for_user(user_id, &txn, ctx).await?;
    let now = Utc::now();
    sessions.retain(|session| session.expires_at > now);
    sessions.sort_by_key(|session| std::cmp::Reverse(session.last_used_at));
    let info = |session: Session| SessionInfo {
        is_this: ctx.session_id() == Some(session.id),
        id: session.id,
        created_at: session.created_at,
        last_used_at: session.last_used_at,
        ip: session.ip,
        user_agent: session.user_agent,
    };
    Ok(sessions.into_iter().map(info).collect())
}

async fn end_one(user_id: UserId, id: SessionId, ctx: &mut Ctx) -> Result<()> {
    let (txn, ctx) = ctx.write_app().await?;
    if !repo::session::delete(user_id, id, &txn, ctx).await? {
        return Err(Error::NotFound("session"));
    }
    txn.commit().await
}

/// Weird: this is how somebody becomes known.
pub async fn log_in(input: CreateSession, client: Client, app: &App) -> Result<NewSession> {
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
    let session = start(known.user_id, client, &txn, app).await?;
    txn.commit().await?;
    note("user_id", tracing::field::display(known.user_id));
    tracing::info!("logged in");
    Ok(session)
}

/// Weird: this logs in whomever it's told to. Check their password first.
pub(super) async fn start(
    user_id: UserId,
    client: Client,
    txn: &AppWriteTxn<'_>,
    app: &App,
) -> Result<NewSession> {
    let now = Utc::now();
    repo::session::delete_expired(now, txn).await?;
    let session = Session {
        id: SessionId::new(),
        token: new_secret(PREFIX),
        user_id,
        created_at: now,
        last_used_at: now,
        expires_at: now + app.setting::<SessionExpiry>(txn).await?.get(),
        ip: client.ip,
        user_agent: client.user_agent,
    };
    repo::session::create(&session, txn).await?;
    let token = session.token;
    Ok(NewSession { token })
}

/// Weird: `Ctx::from_request` calls this to find out who is asking. Puts off the session's expiry,
/// and notes where it was used from.
pub async fn authenticate(token: &str, client: Client, app: &App) -> Result<Caller> {
    let txn = app.weird_read_app().await?;
    let found = repo::session::find_by_token(token, &txn).await?;
    let now = Utc::now();
    let (session, _, permission) = found
        .filter(|(session, user, _)| session.expires_at > now && user.state == UserState::Active)
        .ok_or(Error::WrongToken)?;

    let expires_at = now + app.setting::<SessionExpiry>(&txn).await?.get();
    drop(txn);
    // Later, or if the setting has changed, sooner
    let moved = (expires_at - session.expires_at).abs() >= EXPIRY_STEP;
    if moved || client.ip != session.ip {
        let txn = app.weird_write_app().await?;
        repo::session::set_last_use(session.id, now, expires_at, client, &txn).await?;
        txn.commit().await?;
    }
    Ok(Caller {
        principal: Principal::User(session.user_id),
        session_id: Some(session.id),
        permission: permission.implied(),
    })
}
