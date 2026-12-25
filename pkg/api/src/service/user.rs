//! Users and their passwords. Admins manage them, and anyone can change their own password.
//!
//! There's always at least one admin, once there's a user.

use super::session::{self, NewSession};
use super::valid_name;
use crate::app::App;
use crate::context::{Ctx, Permission, Principal};
use crate::db::AppReadTxn;
use crate::error::{Error, Result};
use crate::model::{PermissionSet, User, UserId, UserPassword};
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
    pub permission: PermissionSet,
}

/// Users with this in their name or email.
pub async fn search(q: String, page: PageRef, ctx: &Ctx) -> Result<Paged<UserInfo>> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let txn = ctx.read_app().await?;
    let users = repo::user::search(q, page, &txn, ctx).await?;
    let ids = users.records.iter().map(|user| user.id.to_string());
    let permissions = repo::permission::get_many(ids.collect(), &txn, ctx).await?;
    let info = |user: User| UserInfo {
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
    let user = find(id, &txn, ctx).await?;
    let permission = repo::permission::get(id, &txn, ctx).await?;
    Ok(UserInfo { user, permission })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateUser {
    pub name: String,
    pub email: String,
    pub password: String,
    pub permission: PermissionSet,
}

pub async fn create(input: CreateUser, ctx: &mut Ctx) -> Result<UserInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let user = new_user(&input.name, &input.email)?;
    let password = new_password(user.id, input.password).await?;
    let permission = input.permission;

    let (txn, ctx) = ctx.write_app().await?;
    repo::user::save(&user, &txn, ctx).await?;
    repo::permission::save(user.id, permission, &txn, ctx).await?;
    repo::user_password::save(&password, &txn, ctx).await?;
    txn.commit().await?;
    Ok(UserInfo { user, permission })
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateUser {
    pub name: Option<String>,
    pub email: Option<String>,
    /// Also logs them out everywhere.
    pub password: Option<String>,
    pub permission: Option<PermissionSet>,
}

pub async fn update(id: UserId, input: UpdateUser, ctx: &mut Ctx) -> Result<UserInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let password = match input.password {
        Some(password) => Some(new_password(id, password).await?),
        None => None,
    };

    let (txn, ctx) = ctx.write_app().await?;
    let mut user = find(id, &txn, ctx).await?;
    if let Some(name) = &input.name {
        user.name = valid_name(name)?;
    }
    if let Some(email) = &input.email {
        user.email = valid_email(email)?;
    }
    repo::user::save(&user, &txn, ctx).await?;
    if let Some(password) = password {
        repo::user_password::save(&password, &txn, ctx).await?;
        session::end_all(id, false, &txn, ctx).await?;
    }
    if let Some(permission) = input.permission {
        repo::permission::save(id, permission, &txn, ctx).await?;
        require_an_admin(&txn, ctx).await?;
    }
    let permission = repo::permission::get(id, &txn, ctx).await?;
    txn.commit().await?;
    Ok(UserInfo { user, permission })
}

/// Deletes a user, with their sessions and API keys.
pub async fn delete(id: UserId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let user = find(id, &txn, ctx).await?;
    repo::user::delete(&user, &txn, ctx).await?;
    require_an_admin(&txn, ctx).await?;
    txn.commit().await?;
    Ok(())
}

/// Who is asking.
#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub kind: PrincipalKind,
    pub id: String,
    pub name: String,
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
    let (kind, id, name) = match ctx.principal() {
        Principal::User(id) => {
            let user = repo::user::get(id, &txn, ctx).await?;
            (PrincipalKind::User, id.to_string(), user.map(|u| u.name))
        }
        Principal::ApiKey(id) => {
            let key = repo::api_key::get(id, &txn, ctx).await?;
            (PrincipalKind::ApiKey, id.to_string(), key.map(|k| k.name))
        }
    };
    Ok(Me {
        kind,
        id,
        // Gone since the request began
        name: name.ok_or(Error::WrongToken)?,
        permission: ctx.permission(),
    })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMyPassword {
    pub current_password: String,
    pub new_password: String,
}

/// Changes the caller's password, and logs them out everywhere else.
pub async fn set_my_password(input: SetMyPassword, ctx: &mut Ctx) -> Result<()> {
    let id = ctx.require_user()?;
    let current = {
        let txn = ctx.read_app().await?;
        repo::user_password::get(id, &txn, ctx).await?
    };
    let hash = current.map(|p| p.bcrypt_hash);
    if !password::verify(input.current_password, hash).await? {
        return Err(Error::WrongPassword);
    }
    let password = new_password(id, input.new_password).await?;

    let (txn, ctx) = ctx.write_app().await?;
    repo::user_password::save(&password, &txn, ctx).await?;
    session::end_all(id, true, &txn, ctx).await?;
    txn.commit().await?;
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
pub async fn first_time_setup(input: FirstTimeSetup, app: &App) -> Result<NewSession> {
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
    let session = session::start(user.id, &txn, app).await?;
    txn.commit().await?;
    tracing::info!(id = %user.id, "created the first user");
    Ok(session)
}

/// Weird: the login page asks this.
pub async fn needs_first_time_setup(app: &App) -> Result<bool> {
    let txn = app.weird_read_app().await?;
    Ok(!repo::user::any_exist(&txn).await?)
}

async fn find(id: UserId, txn: &AppReadTxn, ctx: &Ctx) -> Result<User> {
    let user = repo::user::get(id, txn, ctx).await?;
    user.ok_or(Error::NotFound("user"))
}

/// Call after any change that could take away the last admin, before committing it.
async fn require_an_admin(txn: &AppReadTxn, ctx: &Ctx) -> Result<()> {
    if repo::permission::any_admin_user(txn, ctx).await? {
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
    })
}

async fn new_password(user_id: UserId, password: String) -> Result<UserPassword> {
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
