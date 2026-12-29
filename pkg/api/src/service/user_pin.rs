//! PINs, for logging in from the home screen. Everyone chooses their own, or to have none, and admins can
//! do it for them. An admin has to have one.

use super::user;
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::model::{UserId, UserPin};
use crate::{password, repo};
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMyPin {
    pub current_password: String,
    /// From 4 to 12 digits. Null for no PIN, so that anyone can log in as the caller with a click.
    #[schema(required)]
    pub pin: Option<String>,
}

/// Chooses the caller's PIN.
pub async fn set_mine(input: SetMyPin, ctx: &mut Ctx) -> Result<()> {
    let user_id = ctx.require_user()?;
    user::check_my_password(input.current_password, user_id, ctx).await?;
    save(user_id, input.pin, ctx).await?;
    tracing::info!("chose a PIN");
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPin {
    /// From 4 to 12 digits. Null for no PIN, so that anyone can log in as them with a click.
    #[schema(required)]
    pub pin: Option<String>,
}

/// Gives a user a PIN, instead of the one they had. They need a password first.
pub async fn set(id: UserId, input: SetPin, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    save(id, input.pin, ctx).await?;
    tracing::info!(%id, "gave a user a PIN");
    Ok(())
}

/// Leaves a user to choose a PIN the next time they log in.
pub async fn remove(id: UserId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    user::find(id, &txn, ctx).await?;
    repo::user_pin::delete(id, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(%id, "removed a user's PIN");
    Ok(())
}

async fn save(user_id: UserId, pin: Option<String>, ctx: &mut Ctx) -> Result<()> {
    let length = pin.as_ref().map_or(0, String::len) as u32;
    let bcrypt_hash = match pin {
        Some(pin) => Some(password::hash_pin(pin).await?),
        None => None,
    };
    let (txn, ctx) = ctx.write_app().await?;
    user::find(user_id, &txn, ctx).await?;
    if repo::user_password::get(user_id, &txn, ctx)
        .await?
        .is_none()
    {
        return Err(Error::Invalid("They need a password first"));
    }
    let admin = repo::permission::get(user_id, &txn, ctx).await?.admin;
    if admin && bcrypt_hash.is_none() {
        return Err(Error::Invalid("An admin has to have a PIN"));
    }
    let pin = UserPin {
        user_id,
        bcrypt_hash,
        length,
    };
    repo::user_pin::save(&pin, &txn, ctx).await?;
    txn.commit().await
}
