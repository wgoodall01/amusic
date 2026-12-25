//! Users, for admins. Everyone else has `api::me`.

use super::error::{ApiResult, Body, ErrorResponse, Params, PathId, PathIds};
use crate::context::Ctx;
use crate::model::{SessionId, UserId};
use crate::page::{PageRef, Paged};
use crate::service::password_reset::{self, NewPasswordReset};
use crate::service::session::{self, SessionInfo};
use crate::service::user::{self, CreateUser, SetPassword, UpdateUser, UserInfo};
use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchUsers {
    /// Part of a name or email. Without it, everyone.
    #[serde(default)]
    pub q: String,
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
    ctx: Ctx,
    Params(search): Params<SearchUsers>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<UserInfo>>> {
    Ok(Json(user::search(search.q, page, &ctx).await?))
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
pub async fn get(ctx: Ctx, PathId(id): PathId<UserId>) -> ApiResult<Json<UserInfo>> {
    Ok(Json(user::get(id, &ctx).await?))
}

/// Adds a user, or invites one
#[utoipa::path(
    post,
    path = "/users",
    tag = "User",
    operation_id = "createUser",
    request_body = CreateUser,
    responses((status = 200, body = UserInfo), (status = "default", body = ErrorResponse))
)]
pub async fn create(mut ctx: Ctx, Body(body): Body<CreateUser>) -> ApiResult<Json<UserInfo>> {
    Ok(Json(user::create(body, &mut ctx).await?))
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
    mut ctx: Ctx,
    PathId(id): PathId<UserId>,
    Body(body): Body<UpdateUser>,
) -> ApiResult<Json<UserInfo>> {
    Ok(Json(user::update(id, body, &mut ctx).await?))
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
pub async fn delete(mut ctx: Ctx, PathId(id): PathId<UserId>) -> ApiResult<StatusCode> {
    user::delete(id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sets a user's password
#[utoipa::path(
    post,
    path = "/users/{id}/password",
    tag = "User",
    operation_id = "setUserPassword",
    params(("id" = UserId, Path)),
    request_body = SetPassword,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn set_password(
    mut ctx: Ctx,
    PathId(id): PathId<UserId>,
    Body(body): Body<SetPassword>,
) -> ApiResult<StatusCode> {
    user::set_password(id, body, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RemovePassword {
    /// Also logs them out everywhere.
    #[serde(default)]
    pub end_sessions: bool,
}

/// Removes a user's password, so that they can't log in with one
#[utoipa::path(
    delete,
    path = "/users/{id}/password",
    tag = "User",
    operation_id = "removeUserPassword",
    params(("id" = UserId, Path), RemovePassword),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn remove_password(
    mut ctx: Ctx,
    PathId(id): PathId<UserId>,
    Params(params): Params<RemovePassword>,
) -> ApiResult<StatusCode> {
    user::remove_password(id, params.end_sessions, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes a link for a user to choose a password with
///
/// It works once. Any link they had before stops working.
#[utoipa::path(
    post,
    path = "/users/{id}/password-reset",
    tag = "User",
    operation_id = "createPasswordReset",
    params(("id" = UserId, Path)),
    responses((status = 200, body = NewPasswordReset), (status = "default", body = ErrorResponse))
)]
pub async fn create_password_reset(
    mut ctx: Ctx,
    PathId(id): PathId<UserId>,
) -> ApiResult<Json<NewPasswordReset>> {
    Ok(Json(password_reset::create(id, &mut ctx).await?))
}

/// Lists where a user is logged in, last used first
#[utoipa::path(
    get,
    path = "/users/{id}/sessions",
    tag = "User",
    operation_id = "listUserSessions",
    params(("id" = UserId, Path)),
    responses((status = 200, body = Vec<SessionInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn sessions(ctx: Ctx, PathId(id): PathId<UserId>) -> ApiResult<Json<Vec<SessionInfo>>> {
    Ok(Json(session::list(id, &ctx).await?))
}

/// Logs a user out everywhere
#[utoipa::path(
    delete,
    path = "/users/{id}/sessions",
    tag = "User",
    operation_id = "endUserSessions",
    params(("id" = UserId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn end_sessions(mut ctx: Ctx, PathId(id): PathId<UserId>) -> ApiResult<StatusCode> {
    session::end_all(id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ends one of a user's sessions
#[utoipa::path(
    delete,
    path = "/users/{user_id}/sessions/{id}",
    tag = "User",
    operation_id = "endUserSession",
    params(("user_id" = UserId, Path), ("id" = SessionId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn end_session(
    mut ctx: Ctx,
    PathIds(user_id, id): PathIds<UserId, SessionId>,
) -> ApiResult<StatusCode> {
    session::end(user_id, id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
