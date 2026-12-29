//! Users and their passwords. Admins manage them, and anyone can change their own name, email and
//! password.
//!
//! Once there's a user, there's always at least one admin who can log in with a password.

use super::session::{self, NewSession};
use super::{password_reset, valid_name};
use crate::app::App;
use crate::context::{Client, Ctx, Permission, Principal};
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::{Error, Result};
use crate::model::{PermissionSet, User, UserId, UserPassword, UserState};
use crate::page::{PageRef, Paged};
use crate::{password, repo};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A user and what they may do.
#[derive(Debug, Serialize, ToSchema)]
pub struct UserInfo {
    #[serde(flatten)]
    pub user: User,
    /// Whether they can log in with a password.
    pub has_password: bool,
    /// Of their PIN for the home screen. 0 if they have none, and null if they have yet to choose.
    #[schema(required)]
    pub pin_length: Option<u32>,
    pub permission: PermissionSet,
}

/// Users with this in their name or email.
pub async fn search(q: String, page: PageRef, ctx: &Ctx) -> Result<Paged<UserInfo>> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let txn = ctx.read_app().await?;
    let users = repo::user::search(q, page, &txn, ctx).await?;
    let ids = users.records.iter().map(|user| user.id);
    let passwords = repo::user_password::which_have(ids.clone(), &txn, ctx).await?;
    let pins = repo::user_pin::lengths(ids.clone(), &txn, ctx).await?;
    let ids = ids.map(|id| id.to_string()).collect();
    let permissions = repo::permission::get_many(ids, &txn, ctx).await?;
    let info = |user: User| UserInfo {
        has_password: passwords.contains(&user.id.to_string()),
        pin_length: pins.get(&user.id.to_string()).copied(),
        permission: permissions[&user.id.to_string()],
        user,
    };
    Ok(Paged {
        records: users.records.into_iter().map(info).collect(),
        next_cursor: users.next_cursor,
    })
}

pub async fn get(id: UserId, ctx: &Ctx) -> Result<UserInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let txn = ctx.read_app().await?;
    info(find(id, &txn, ctx).await?, &txn, ctx).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateUser {
    pub name: String,
    pub email: String,
    /// Without one they're invited: make a link for them to choose their own.
    pub password: Option<String>,
    pub permission: PermissionSet,
}

pub async fn create(input: CreateUser, ctx: &mut Ctx) -> Result<UserInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let mut user = new_user(&input.name, &input.email)?;
    let password = match input.password {
        Some(password) => Some(new_password(user.id, password).await?),
        None => None,
    };
    if password.is_none() {
        user.state = UserState::Invited;
    }

    let (txn, ctx) = ctx.write_app().await?;
    repo::user::save(&user, &txn, ctx).await?;
    repo::permission::save(user.id, input.permission.implied(), &txn, ctx).await?;
    if let Some(password) = password {
        repo::user_password::save(&password, &txn, ctx).await?;
    }
    let info = info(user, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(id = %info.user.id, "created a user");
    Ok(info)
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateUser {
    pub name: Option<String>,
    pub email: Option<String>,
    pub permission: Option<PermissionSet>,
    /// Disabling a user logs them out everywhere, and cancels their link.
    pub disabled: Option<bool>,
}

pub async fn update(id: UserId, input: UpdateUser, ctx: &mut Ctx) -> Result<UserInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let mut user = find(id, &txn, ctx).await?;
    if let Some(name) = &input.name {
        user.name = valid_name(name)?;
    }
    if let Some(email) = &input.email {
        user.email = valid_email(email)?;
    }
    match input.disabled {
        Some(true) => {
            user.state = UserState::Disabled;
            session::end_all_of(id, &txn, ctx).await?;
            password_reset::cancel(id, &txn, ctx).await?;
        }
        Some(false) if user.state == UserState::Disabled => {
            let password = repo::user_password::get(id, &txn, ctx).await?;
            user.state = match password {
                Some(_) => UserState::Active,
                None => UserState::Invited,
            };
        }
        _ => {}
    }
    repo::user::save(&user, &txn, ctx).await?;
    if let Some(permission) = input.permission {
        let permission = permission.implied();
        repo::permission::save(id, permission, &txn, ctx).await?;
        if permission.admin {
            repo::user_pin::delete_if_none(id, &txn, ctx).await?;
        }
    }
    if input.permission.is_some() || input.disabled.is_some() {
        require_an_admin(&txn, ctx).await?;
    }
    let info = info(user, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(%id, "changed a user");
    Ok(info)
}

/// Deletes a user, with their sessions and API keys.
pub async fn delete(id: UserId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let user = find(id, &txn, ctx).await?;
    repo::user::delete(&user, &txn, ctx).await?;
    require_an_admin(&txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(%id, "deleted a user");
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPassword {
    pub password: String,
    /// Also logs them out everywhere.
    pub end_sessions: bool,
}

/// Gives a user a password, instead of the one they had. An invited user becomes active.
pub async fn set_password(id: UserId, input: SetPassword, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let password = new_password(id, input.password).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let mut user = find(id, &txn, ctx).await?;
    if user.state == UserState::Invited {
        user.state = UserState::Active;
        repo::user::save(&user, &txn, ctx).await?;
    }
    change_password(&password, input.end_sessions, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(%id, "gave a user a password");
    Ok(())
}

/// Leaves a user without a password, so that they can't log in with one.
pub async fn remove_password(id: UserId, end_sessions: bool, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    find(id, &txn, ctx).await?;
    repo::user_password::delete(id, &txn, ctx).await?;
    repo::user_pin::delete(id, &txn, ctx).await?;
    require_an_admin(&txn, ctx).await?;
    password_reset::cancel(id, &txn, ctx).await?;
    if end_sessions {
        session::end_all_of(id, &txn, ctx).await?;
    }
    txn.commit().await?;
    tracing::info!(%id, "removed a user's password");
    Ok(())
}

/// Who is asking.
#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub kind: PrincipalKind,
    pub id: String,
    pub name: String,
    /// Null for an API key.
    #[schema(required)]
    pub email: Option<String>,
    /// Everything they may do, counting what admin implies and the limits of an API key's owner.
    pub permission: PermissionSet,
}

#[derive(Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    User,
    ApiKey,
}

pub async fn me(ctx: &Ctx) -> Result<Me> {
    let txn = ctx.read_app().await?;
    let gone = Error::WrongToken; // Since the request began
    let (kind, id, name, email) = match ctx.principal() {
        Principal::User(id) => {
            let user = repo::user::get(id, &txn, ctx).await?.ok_or(gone)?;
            (
                PrincipalKind::User,
                id.to_string(),
                user.name,
                Some(user.email),
            )
        }
        Principal::ApiKey(id) => {
            let key = repo::api_key::get(id, &txn, ctx).await?.ok_or(gone)?;
            (PrincipalKind::ApiKey, id.to_string(), key.name, None)
        }
    };
    Ok(Me {
        kind,
        id,
        name,
        email,
        permission: ctx.permission(),
    })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateMe {
    pub name: Option<String>,
    /// Changing it needs `current_password`, because it's what the caller logs in with.
    pub email: Option<String>,
    pub current_password: Option<String>,
}

pub async fn update_me(input: UpdateMe, ctx: &mut Ctx) -> Result<Me> {
    let id = ctx.require_user()?;
    let name = input.name.as_deref().map(valid_name).transpose()?;
    let email = input.email.as_deref().map(valid_email).transpose()?;
    if let Some(email) = &email {
        let user = find(id, &ctx.read_app().await?, ctx).await?;
        if user.email != *email {
            check_my_password(input.current_password.unwrap_or_default(), id, ctx).await?;
        }
    }

    {
        let (txn, ctx) = ctx.write_app().await?;
        let mut user = find(id, &txn, ctx).await?;
        user.name = name.unwrap_or(user.name);
        user.email = email.unwrap_or(user.email);
        repo::user::save(&user, &txn, ctx).await?;
        txn.commit().await?;
    }
    me(ctx).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMyPassword {
    pub current_password: String,
    pub new_password: String,
    /// Also logs the caller out everywhere, here too.
    pub end_sessions: bool,
}

/// Changes the caller's password.
pub async fn set_my_password(input: SetMyPassword, ctx: &mut Ctx) -> Result<()> {
    let id = ctx.require_user()?;
    check_my_password(input.current_password, id, ctx).await?;
    let password = new_password(id, input.new_password).await?;
    let (txn, ctx) = ctx.write_app().await?;
    change_password(&password, input.end_sessions, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!("changed their own password");
    Ok(())
}

pub(super) async fn check_my_password(password: String, id: UserId, ctx: &Ctx) -> Result<()> {
    let current = {
        let txn = ctx.read_app().await?;
        repo::user_password::get(id, &txn, ctx).await?
    };
    let hash = current.map(|p| p.bcrypt_hash);
    let verify = password::verify(password, hash);
    if ctx.app().attempts.limit(id, verify).await? {
        Ok(())
    } else {
        Err(Error::WrongPassword)
    }
}

/// Every way to set a password that needs a login goes through here.
async fn change_password(
    password: &UserPassword,
    end_sessions: bool,
    txn: &AppWriteTxn<'_>,
    ctx: &Ctx,
) -> Result<()> {
    repo::user_password::save(password, txn, ctx).await?;
    repo::user_pin::delete(password.user_id, txn, ctx).await?;
    password_reset::cancel(password.user_id, txn, ctx).await?;
    if end_sessions {
        session::end_all_of(password.user_id, txn, ctx).await?;
    }
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FirstTimeSetup {
    pub name: String,
    pub email: String,
    pub password: String,
}

/// Weird: anybody can create the first user, who is an admin, and be logged in as them. It only
/// works while there are no users.
pub async fn first_time_setup(
    input: FirstTimeSetup,
    client: Client,
    app: &App,
) -> Result<NewSession> {
    // Before hashing, which is slow
    if !needs_first_time_setup(app).await? {
        return Err(Error::AlreadySetUp);
    }
    let user = new_user(&input.name, &input.email)?;
    let password = new_password(user.id, input.password).await?;

    let txn = app.weird_write_app().await?;
    // Again, because somebody else may have been first
    if repo::user::any_exist(&txn).await? {
        return Err(Error::AlreadySetUp);
    }
    repo::user::create_first_admin(&user, &password, &txn).await?;
    let session = session::start(user.id, client, &txn, app).await?;
    txn.commit().await?;
    tracing::info!(id = %user.id, "created the first user");
    Ok(session)
}

/// Weird: the login page asks this.
pub async fn needs_first_time_setup(app: &App) -> Result<bool> {
    let txn = app.weird_read_app().await?;
    Ok(!repo::user::any_exist(&txn).await?)
}

async fn info(user: User, txn: &AppReadTxn, ctx: &Ctx) -> Result<UserInfo> {
    let pins = repo::user_pin::lengths([user.id], txn, ctx).await?;
    Ok(UserInfo {
        has_password: repo::user_password::get(user.id, txn, ctx).await?.is_some(),
        pin_length: pins.into_values().next(),
        permission: repo::permission::get(user.id, txn, ctx).await?,
        user,
    })
}

pub(super) async fn find(id: UserId, txn: &AppReadTxn, ctx: &Ctx) -> Result<User> {
    let user = repo::user::get(id, txn, ctx).await?;
    user.ok_or(Error::NotFound("user"))
}

/// Call after any change that could take away the last admin, before committing it.
async fn require_an_admin(txn: &AppReadTxn, ctx: &Ctx) -> Result<()> {
    if repo::permission::any_admin_can_log_in(txn, ctx).await? {
        Ok(())
    } else {
        Err(Error::LastAdmin)
    }
}

fn new_user(name: &str, email: &str) -> Result<User> {
    Ok(User {
        id: UserId::new(),
        name: valid_name(name)?,
        email: valid_email(email)?,
        state: UserState::Active,
    })
}

/// Hashes it, which is slow, so not in a write.
pub(super) async fn new_password(user_id: UserId, password: String) -> Result<UserPassword> {
    Ok(UserPassword {
        user_id,
        bcrypt_hash: password::hash(password).await?,
        set_at: Utc::now(),
    })
}

fn valid_email(email: &str) -> Result<String> {
    let email = email.trim();
    match email.split_once('@') {
        Some((user, host)) if !user.is_empty() && !host.is_empty() => Ok(email.to_string()),
        _ => Err(Error::Invalid("That isn't an email address")),
    }
}
