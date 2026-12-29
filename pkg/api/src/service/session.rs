//! Logging in and out. Admins can end anyone's sessions, and everyone their own.

use super::new_secret;
use crate::app::App;
use crate::config::{LoginScreen, SessionExpiry};
use crate::context::{Caller, Client, Ctx, Permission, Principal};
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::{Error, Result};
use crate::log::note;
use crate::model::{Profile, Session, SessionId, UserId, UserState};
use crate::text::sort_key;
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

/// What the login page should show.
#[derive(Debug, Serialize, ToSchema)]
pub struct AuthMetadata {
    /// Whether there are no users yet, so that it's time for the first-time setup.
    pub needs_first_time_setup: bool,
    pub login_screen: LoginScreen,
    /// Whom to choose from on the home screen. Empty if there isn't one.
    pub profiles: Vec<Profile>,
}

/// Weird: the login page asks this. With a home screen, everyone may know who the users are.
pub async fn metadata(app: &App) -> Result<AuthMetadata> {
    let txn = app.weird_read_app().await?;
    let login_screen: LoginScreen = app.setting(&txn).await?;
    let mut profiles = match login_screen {
        LoginScreen::Home => repo::user_pin::profiles(&txn).await?,
        LoginScreen::Credentials => Vec::new(),
    };
    profiles.sort_by_cached_key(|profile| (sort_key(&profile.name), profile.user_id.to_string()));
    Ok(AuthMetadata {
        needs_first_time_setup: super::user::needs_first_time_setup(app).await?,
        login_screen,
        profiles,
    })
}

/// Weird: this is how somebody becomes known.
pub async fn log_in(input: CreateSession, client: Client, app: &App) -> Result<NewSession> {
    let email = input.email.trim().to_ascii_lowercase();
    check_and_start(Secret::Password(email), input.password, client, app).await
}

/// Someone from the home screen, and how they show that it's them.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateProfileSession {
    pub user_id: UserId,
    pub proof: Proof,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Proof {
    /// For those who chose to have no PIN.
    None,
    Pin {
        pin: String,
    },
    /// For those who have yet to choose a PIN. Works for the others too.
    Password {
        password: String,
    },
}

/// Weird: this is how somebody becomes known, on the home screen. Without one, it refuses everybody.
pub async fn log_in_as(
    input: CreateProfileSession,
    client: Client,
    app: &App,
) -> Result<NewSession> {
    let CreateProfileSession { user_id, proof } = input;
    let screen: LoginScreen = app.setting(&app.weird_read_app().await?).await?;
    if screen != LoginScreen::Home {
        return Err(Error::NoHomeScreen);
    }
    match proof {
        Proof::None => {
            let txn = app.weird_write_app().await?;
            let pin = repo::user_pin::find(user_id, &txn).await?;
            pin.filter(|pin| pin.bcrypt_hash.is_none())
                .ok_or(Error::WrongPin)?;
            start_and_commit(user_id, client, txn, app).await
        }
        Proof::Pin { pin } => check_and_start(Secret::PinOf(user_id), pin, client, app).await,
        Proof::Password { password } => {
            check_and_start(Secret::PasswordOf(user_id), password, client, app).await
        }
    }
}

/// What somebody has to know to log in.
#[derive(Hash)]
enum Secret {
    /// Of whoever has this email.
    Password(String),
    PasswordOf(UserId),
    PinOf(UserId),
}

impl Secret {
    /// Weird: whose it is, and its hash. None if nobody can log in with it.
    async fn find(&self, txn: &AppReadTxn) -> Result<Option<(UserId, String)>> {
        let password = match self {
            Self::Password(email) => repo::user_password::find_by_email(email, txn).await?,
            Self::PasswordOf(user_id) => repo::user_password::find(*user_id, txn).await?,
            Self::PinOf(user_id) => {
                let pin = repo::user_pin::find(*user_id, txn).await?;
                return Ok(pin.and_then(|pin| Some((pin.user_id, pin.bcrypt_hash?))));
            }
        };
        Ok(password.map(|password| (password.user_id, password.bcrypt_hash)))
    }

    fn wrong(&self) -> Error {
        match self {
            Self::Password(_) => Error::WrongLogin,
            Self::PasswordOf(_) => Error::WrongPassword,
            Self::PinOf(_) => Error::WrongPin,
        }
    }
}

/// Weird: logs in whoever knows the secret.
async fn check_and_start(
    secret: Secret,
    said: String,
    client: Client,
    app: &App,
) -> Result<NewSession> {
    let known = secret.find(&app.weird_read_app().await?).await?;
    let verify = password::verify(said, known.as_ref().map(|(_, hash)| hash.clone()));
    // Somebody who doesn't exist has a limit too, or else that would tell
    let ok = match &known {
        Some((user_id, _)) => app.attempts.limit(user_id, verify).await?,
        None => app.attempts.limit(&secret, verify).await?,
    };
    let known = known.filter(|_| ok).ok_or_else(|| secret.wrong())?;

    let txn = app.weird_write_app().await?;
    // Checking took a while: the secret may have changed, or the user may be gone
    if secret.find(&txn).await?.as_ref() != Some(&known) {
        return Err(secret.wrong());
    }
    start_and_commit(known.0, client, txn, app).await
}

/// Weird: like `start`.
async fn start_and_commit(
    user_id: UserId,
    client: Client,
    txn: AppWriteTxn<'_>,
    app: &App,
) -> Result<NewSession> {
    let session = start(user_id, client, &txn, app).await?;
    txn.commit().await?;
    note("user_id", tracing::field::display(user_id));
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
