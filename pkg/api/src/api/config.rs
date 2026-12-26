use super::error::{ApiResult, Body, ErrorResponse, PathId};
use crate::context::Ctx;
use crate::service::config::{self, ConfigEntry, SetConfig};
use axum::Json;
use axum::http::StatusCode;

/// Lists every setting
#[utoipa::path(
    get,
    path = "/config",
    tag = "Setting",
    operation_id = "admin_config_list",
    responses((status = 200, body = Vec<ConfigEntry>), (status = "default", body = ErrorResponse))
)]
pub async fn list(ctx: Ctx) -> ApiResult<Json<Vec<ConfigEntry>>> {
    Ok(Json(config::list(&ctx).await?))
}

/// Changes a setting
#[utoipa::path(
    put,
    path = "/config/{id}",
    tag = "Setting",
    operation_id = "admin_config_set",
    params(("id" = String, Path, example = "session.expiry_ms")),
    request_body = SetConfig,
    responses((status = 200, body = ConfigEntry), (status = "default", body = ErrorResponse))
)]
pub async fn set(
    mut ctx: Ctx,
    PathId(id): PathId<String>,
    Body(body): Body<SetConfig>,
) -> ApiResult<Json<ConfigEntry>> {
    Ok(Json(config::set(id, body, &mut ctx).await?))
}

/// Puts a setting back to its default
#[utoipa::path(
    delete,
    path = "/config/{id}",
    tag = "Setting",
    operation_id = "admin_config_reset",
    params(("id" = String, Path, example = "session.expiry_ms")),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn reset(mut ctx: Ctx, PathId(id): PathId<String>) -> ApiResult<StatusCode> {
    config::reset(id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
