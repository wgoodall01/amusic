use super::error::{ApiResult, Body, ErrorResponse, Params, PathId};
use crate::context::Ctx;
use crate::model::UserId;
use crate::page::{PageRef, Paged};
use crate::service::user::{self, CreateUser, UpdateUser, UserInfo};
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

/// Adds a user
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
