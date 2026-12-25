use super::error::{ApiResult, Body, ErrorResponse};
use crate::context::Ctx;
use crate::service::user::{self, Me, SetMyPassword};
use axum::Json;
use axum::http::StatusCode;

/// Who you are, and what you may do
#[utoipa::path(
    get,
    path = "/me",
    tag = "Login",
    operation_id = "getMe",
    responses((status = 200, body = Me), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx) -> ApiResult<Json<Me>> {
    Ok(Json(user::me(&ctx).await?))
}

/// Changes your password, and logs you out everywhere else
#[utoipa::path(
    post,
    path = "/me/password",
    tag = "Login",
    operation_id = "setMyPassword",
    request_body = SetMyPassword,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn set_password(mut ctx: Ctx, Body(body): Body<SetMyPassword>) -> ApiResult<StatusCode> {
    user::set_my_password(body, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
