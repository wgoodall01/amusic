//! Links for choosing a password without knowing the old one: to accept an invitation, or because it
//! was forgotten. An admin makes one, and passes it on.
//!
//! A user has one at most. It works once, and a new one, or any other change to their password,
//! cancels it.

use super::{new_secret, user, valid_name};
use crate::app::App;
use crate::config::PasswordResetExpiry;
use crate::context::{Ctx, Permission};
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::{Error, Result};
use crate::model::{PasswordReset, ResetKind, User, UserId, UserState};
use crate::repo;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct NewPasswordReset {
    pub kind: ResetKind,
    /// The link is `/reset?code=` and this, on the web app. The API doesn't show it again.
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

/// Makes a link for a user. The one they had stops working.
pub async fn create(user_id: UserId, ctx: &mut Ctx) -> Result<NewPasswordReset> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let kind = match user::find(user_id, &txn, ctx).await?.state {
        UserState::Invited => ResetKind::Invite,
        UserState::Active => ResetKind::Reset,
        UserState::Disabled => return Err(Error::UserDisabled),
    };
    let now = Utc::now();
    let expiry = ctx.app().setting::<PasswordResetExpiry>(&txn).await?;
    let reset = PasswordReset {
        user_id,
        kind,
        token: new_secret(""),
        created_at: now,
        expires_at: now + expiry.get(),
    };
    repo::password_reset::save(&reset, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(id = %user_id, ?kind, "created a link to choose a password");
    Ok(NewPasswordReset {
        kind,
        code: reset.token,
        expires_at: reset.expires_at,
    })
}

/// Call whenever a user's password changes.
pub(super) async fn cancel(user_id: UserId, txn: &AppWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    repo::password_reset::delete(user_id, txn, ctx).await
}

/// Whose password a link is for.
#[derive(Debug, Serialize, ToSchema)]
pub struct PasswordResetInfo {
    pub kind: ResetKind,
    pub name: String,
    pub email: String,
}

/// Weird: whoever has a link can see whom it's for.
pub async fn get(code: &str, app: &App) -> Result<PasswordResetInfo> {
    let txn = app.weird_read_app().await?;
    let (reset, user) = find(code, &txn).await?;
    Ok(PasswordResetInfo {
        kind: reset.kind,
        name: user.name,
        email: user.email,
    })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CompletePasswordReset {
    pub code: String,
    /// What to be called, instead of what the admin put.
    pub name: Option<String>,
    pub password: String,
    /// Also logs them out everywhere.
    pub end_sessions: bool,
}

/// Weird: whoever has a link can choose a password, once. The old one stops working.
pub async fn complete(input: CompletePasswordReset, app: &App) -> Result<()> {
    // Before hashing, which is slow
    let (_, user) = find(&input.code, &app.weird_read_app().await?).await?;
    let name = input.name.as_deref().map(valid_name).transpose()?;
    let password = user::new_password(user.id, input.password).await?;

    let txn = app.weird_write_app().await?;
    // Again, because it may have been used or canceled meanwhile
    let (_, mut user) = find(&input.code, &txn).await?;
    user.state = UserState::Active;
    if let Some(name) = name {
        user.name = name;
    }
    repo::password_reset::complete(&user, &password, input.end_sessions, &txn).await?;
    txn.commit().await?;
    tracing::info!(id = %user.id, "chose a password, with a link");
    Ok(())
}

/// Weird: one that still works.
async fn find(code: &str, txn: &AppReadTxn) -> Result<(PasswordReset, User)> {
    let found = repo::password_reset::find_by_token(code, txn).await?;
    found
        .filter(|(reset, user)| reset.expires_at > Utc::now() && user.state != UserState::Disabled)
        .ok_or(Error::WrongResetCode)
}
