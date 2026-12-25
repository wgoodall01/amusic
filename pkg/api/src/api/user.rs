//! Users. All of this is for admins.

use super::{PageRef, Paged, permissions};
use crate::auth::{self, Principal};
use crate::error::{ApiError, ApiResult, Body, ErrorResponse, Params, PathId};
use crate::model::{Permission, PrincipalPermission, User, UserId};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use derepo::sqlite::{Connection, Transaction};
use derepo::{Filter, Model, Sql, save, sql};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

const EMAIL_TAKEN: &str = "Someone has that email already";

pub fn valid_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request("The name can't be empty"));
    }
    Ok(name.to_string())
}

pub fn valid_email(email: &str) -> ApiResult<String> {
    let email = email.trim();
    match email.split_once('@') {
        Some((user, host)) if !user.is_empty() && !host.is_empty() => Ok(email.to_string()),
        _ => Err(ApiError::bad_request("That isn't an email address")),
    }
}

/// A user and what they may do.
#[derive(Debug, Serialize, ToSchema)]
pub struct UserInfo {
    #[serde(flatten)]
    pub user: User,
    pub permission: Permission,
}

async fn find(txn: &Transaction, id: UserId) -> ApiResult<User> {
    let user = User::try_get(id, txn).await?;
    user.ok_or_else(|| ApiError::not_found("No such user"))
}

/// Call after any change that could take away the last admin, before committing it.
async fn require_an_admin(txn: &Transaction) -> ApiResult<()> {
    let any = txn.call(|conn| {
        let sql = "SELECT EXISTS (SELECT 1 FROM permission WHERE admin AND principal GLOB 'usr_*')";
        conn.query_row(sql, [], |row| row.get(0))
    });
    let any: bool = any.await?;
    if any {
        Ok(())
    } else {
        Err(ApiError::conflict("There has to be at least one admin"))
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchUsers {
    /// Part of a name or email. Without it, everyone.
    #[serde(default)]
    pub q: String,
}

impl Filter for SearchUsers {
    type Model = User;

    fn to_sql(&self) -> Sql {
        let q = self.q.trim();
        sql!("(instr(lower(name), lower({q})) OR instr(lower(email), lower({q})))")
    }
}

/// Finds users
#[utoipa::path(
    get,
    path = "/users/search",
    tag = "User",
    operation_id = "searchUsers",
    params(SearchUsers, PageRef),
    responses((status = 200, body = Paged<UserInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    State(db): State<Connection>,
    principal: Principal,
    Params(search): Params<SearchUsers>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<UserInfo>>> {
    principal.require_admin()?;
    let users = page.get(User::list().filter(search), &db).await?;
    let ids = users.records.iter().map(|user| user.id.to_string());
    let mut permissions = permissions(ids.collect(), &db).await?;
    // One is missing only if the user was deleted since
    let info = |user: User| {
        let permission = permissions.remove(&user.id.to_string())?;
        Some(UserInfo { user, permission })
    };
    Ok(Json(Paged {
        records: users.records.into_iter().filter_map(info).collect(),
        next_cursor: users.next_cursor,
    }))
}

/// Gets a user
#[utoipa::path(
    get,
    path = "/users/{id}",
    tag = "User",
    operation_id = "getUser",
    params(("id" = UserId, Path)),
    responses((status = 200, body = UserInfo), (status = "default", body = ErrorResponse))
)]
pub async fn get(
    State(db): State<Connection>,
    principal: Principal,
    PathId(id): PathId<UserId>,
) -> ApiResult<Json<UserInfo>> {
    principal.require_admin()?;
    let txn = db.begin().await?;
    let user = find(&txn, id).await?;
    let permission = PrincipalPermission::get(id.to_string(), &txn)
        .await?
        .permission;
    Ok(Json(UserInfo { user, permission }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateUser {
    pub name: String,
    pub email: String,
    pub password: String,
    pub permission: Permission,
}

/// Adds a user
#[utoipa::path(
    post,
    path = "/users",
    tag = "User",
    operation_id = "createUser",
    request_body = CreateUser,
    responses((status = 200, body = UserInfo), (status = "default", body = ErrorResponse))
)]
pub async fn create(
    State(db): State<Connection>,
    principal: Principal,
    Body(body): Body<CreateUser>,
) -> ApiResult<Json<UserInfo>> {
    principal.require_admin()?;
    let bcrypt_hash = auth::hash_password(body.password).await?;
    let user = User {
        id: UserId::new(),
        name: valid_name(&body.name)?,
        email: valid_email(&body.email)?,
    };
    let permission = body.permission;
    let txn = db.begin().await?;
    save(&user, &txn)
        .await
        .map_err(ApiError::conflict_if_taken(EMAIL_TAKEN))?;
    permission.save(&txn, user.id).await?;
    auth::save_password(&txn, user.id, bcrypt_hash).await?;
    txn.commit().await?;
    Ok(Json(UserInfo { user, permission }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateUser {
    pub name: Option<String>,
    pub email: Option<String>,
    /// Also logs them out everywhere.
    pub password: Option<String>,
    pub permission: Option<Permission>,
}

/// Changes a user. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/users/{id}",
    tag = "User",
    operation_id = "updateUser",
    params(("id" = UserId, Path)),
    request_body = UpdateUser,
    responses((status = 200, body = UserInfo), (status = "default", body = ErrorResponse))
)]
pub async fn update(
    State(db): State<Connection>,
    principal: Principal,
    PathId(id): PathId<UserId>,
    Body(body): Body<UpdateUser>,
) -> ApiResult<Json<UserInfo>> {
    principal.require_admin()?;
    let bcrypt_hash = match body.password {
        Some(password) => Some(auth::hash_password(password).await?),
        None => None,
    };
    let txn = db.begin().await?;
    let mut user = find(&txn, id).await?;
    if let Some(name) = &body.name {
        user.name = valid_name(name)?;
    }
    if let Some(email) = &body.email {
        user.email = valid_email(email)?;
    }
    save(&user, &txn)
        .await
        .map_err(ApiError::conflict_if_taken(EMAIL_TAKEN))?;
    if let Some(bcrypt_hash) = bcrypt_hash {
        auth::save_password(&txn, id, bcrypt_hash).await?;
        auth::delete_sessions(&txn, id, None).await?;
    }
    if let Some(permission) = body.permission {
        permission.save(&txn, id).await?;
        require_an_admin(&txn).await?;
    }
    let permission = PrincipalPermission::get(id.to_string(), &txn)
        .await?
        .permission;
    txn.commit().await?;
    Ok(Json(UserInfo { user, permission }))
}

/// Deletes a user, with their sessions and API keys
#[utoipa::path(
    delete,
    path = "/users/{id}",
    tag = "User",
    operation_id = "deleteUser",
    params(("id" = UserId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn delete(
    State(db): State<Connection>,
    principal: Principal,
    PathId(id): PathId<UserId>,
) -> ApiResult<StatusCode> {
    principal.require_admin()?;
    let txn = db.begin().await?;
    let user = find(&txn, id).await?;
    derepo::delete(&user, &txn).await?;
    require_an_admin(&txn).await?;
    txn.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
