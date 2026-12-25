use super::error::{ApiResult, Body, ErrorResponse, Params, PathId};
use crate::context::Ctx;
use crate::model::ApiKeyId;
use crate::page::{PageRef, Paged};
use crate::service::api_key::{self, ApiKeyInfo, CreateApiKey, CreatedApiKey, UpdateApiKey};
use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchApiKeys {
    /// Part of a name. Without it, every key.
    #[serde(default)]
    pub q: String,
}

/// Finds API keys: everyone's for an admin, otherwise your own
#[utoipa::path(
    get,
    path = "/api-keys/search",
    tag = "API key",
    operation_id = "searchApiKeys",
    params(SearchApiKeys, PageRef),
    responses((status = 200, body = Paged<ApiKeyInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    Params(search): Params<SearchApiKeys>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<ApiKeyInfo>>> {
    Ok(Json(api_key::search(search.q, page, &ctx).await?))
}

/// Gets an API key
#[utoipa::path(
    get,
    path = "/api-keys/{id}",
    tag = "API key",
    operation_id = "getApiKey",
    params(("id" = ApiKeyId, Path)),
    responses((status = 200, body = ApiKeyInfo), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx, PathId(id): PathId<ApiKeyId>) -> ApiResult<Json<ApiKeyInfo>> {
    Ok(Json(api_key::get(id, &ctx).await?))
}

/// Creates an API key
#[utoipa::path(
    post,
    path = "/api-keys",
    tag = "API key",
    operation_id = "createApiKey",
    request_body = CreateApiKey,
    responses((status = 200, body = CreatedApiKey), (status = "default", body = ErrorResponse))
)]
pub async fn create(
    mut ctx: Ctx,
    Body(body): Body<CreateApiKey>,
) -> ApiResult<Json<CreatedApiKey>> {
    Ok(Json(api_key::create(body, &mut ctx).await?))
}

/// Changes an API key. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/api-keys/{id}",
    tag = "API key",
    operation_id = "updateApiKey",
    params(("id" = ApiKeyId, Path)),
    request_body = UpdateApiKey,
    responses((status = 200, body = ApiKeyInfo), (status = "default", body = ErrorResponse))
)]
pub async fn update(
    mut ctx: Ctx,
    PathId(id): PathId<ApiKeyId>,
    Body(body): Body<UpdateApiKey>,
) -> ApiResult<Json<ApiKeyInfo>> {
    Ok(Json(api_key::update(id, body, &mut ctx).await?))
}

/// Deletes an API key, which stops working at once
#[utoipa::path(
    delete,
    path = "/api-keys/{id}",
    tag = "API key",
    operation_id = "deleteApiKey",
    params(("id" = ApiKeyId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn delete(mut ctx: Ctx, PathId(id): PathId<ApiKeyId>) -> ApiResult<StatusCode> {
    api_key::delete(id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
