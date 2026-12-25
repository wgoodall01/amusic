//! The caller's own account. None of these take a user's id, so that they can't reach anyone else's.

use super::error::{ApiResult, Body, ErrorResponse, PathId};
use crate::context::Ctx;
use crate::model::SessionId;
use crate::service::session::{self, SessionInfo};
use crate::service::user::{self, Me, SetMyPassword, UpdateMe};
use axum::Json;
use axum::http::StatusCode;

/// Who you are, and what you may do
#[utoipa::path(
    get,
    path = "/me",
    tag = "Me",
    operation_id = "getMe",
    responses((status = 200, body = Me), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx) -> ApiResult<Json<Me>> {
    Ok(Json(user::me(&ctx).await?))
}

/// Changes your name or email. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/me",
    tag = "Me",
    operation_id = "updateMe",
    request_body = UpdateMe,
    responses((status = 200, body = Me), (status = "default", body = ErrorResponse))
)]
pub async fn update(mut ctx: Ctx, Body(body): Body<UpdateMe>) -> ApiResult<Json<Me>> {
    Ok(Json(user::update_me(body, &mut ctx).await?))
}

/// Changes your password
#[utoipa::path(
    post,
    path = "/me/password",
    tag = "Me",
    operation_id = "setMyPassword",
    request_body = SetMyPassword,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn set_password(mut ctx: Ctx, Body(body): Body<SetMyPassword>) -> ApiResult<StatusCode> {
    user::set_my_password(body, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Lists where you're logged in, last used first
#[utoipa::path(
    get,
    path = "/me/sessions",
    tag = "Me",
    operation_id = "listMySessions",
    responses((status = 200, body = Vec<SessionInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn sessions(ctx: Ctx) -> ApiResult<Json<Vec<SessionInfo>>> {
    Ok(Json(session::list_mine(&ctx).await?))
}

/// Logs you out everywhere, here too
#[utoipa::path(
    delete,
    path = "/me/sessions",
    tag = "Me",
    operation_id = "endMySessions",
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn end_sessions(mut ctx: Ctx) -> ApiResult<StatusCode> {
    session::end_all_mine(&mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ends one of your sessions
#[utoipa::path(
    delete,
    path = "/me/sessions/{id}",
    tag = "Me",
    operation_id = "endMySession",
    params(("id" = SessionId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn end_session(mut ctx: Ctx, PathId(id): PathId<SessionId>) -> ApiResult<StatusCode> {
    session::end_mine(id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
