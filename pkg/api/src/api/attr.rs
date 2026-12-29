use super::error::{ApiResult, Body, ErrorResponse, InLibrary, PathId};
use crate::attr::Attr;
use crate::context::Ctx;
use crate::model::LibraryId;
use crate::service::attr::{self, AttrDetail, AttrInfo, LibraryConfig, UpdateAttr};
use axum::Json;
use axum::http::StatusCode;

/// Gets what it takes to show what's in a library, such as its attributes
#[utoipa::path(
    get,
    path = "/library/{library_id}/config",
    tag = "Attribute",
    operation_id = "library_config_get",
    params(("library_id" = LibraryId, Path)),
    responses((status = 200, body = LibraryConfig), (status = "default", body = ErrorResponse))
)]
pub async fn config(
    ctx: Ctx,
    PathId(library): PathId<LibraryId>,
) -> ApiResult<Json<LibraryConfig>> {
    Ok(Json(attr::config(library, &ctx).await?))
}

/// Creates an attribute, with a slug that begins with an underscore
#[utoipa::path(
    post,
    path = "/library/{library_id}/attr",
    tag = "Attribute",
    operation_id = "library_attr_create",
    params(("library_id" = LibraryId, Path)),
    request_body = Attr,
    responses((status = 200, body = AttrInfo), (status = "default", body = ErrorResponse))
)]
pub async fn create(
    mut ctx: Ctx,
    PathId(library): PathId<LibraryId>,
    Body(body): Body<Attr>,
) -> ApiResult<Json<AttrInfo>> {
    Ok(Json(attr::create(library, body, &mut ctx).await?))
}

/// Gets an attribute, and how much it's used
#[utoipa::path(
    get,
    path = "/library/{library_id}/attr/{slug}",
    tag = "Attribute",
    operation_id = "library_attr_get",
    params(("library_id" = LibraryId, Path), ("slug" = String, Path)),
    responses((status = 200, body = AttrDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(
    ctx: Ctx,
    InLibrary(library, slug): InLibrary<String>,
) -> ApiResult<Json<AttrDetail>> {
    Ok(Json(attr::get(library, &slug, &ctx).await?))
}

/// Changes an attribute that isn't built in. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/library/{library_id}/attr/{slug}",
    tag = "Attribute",
    operation_id = "library_attr_update",
    params(("library_id" = LibraryId, Path), ("slug" = String, Path)),
    request_body = UpdateAttr,
    responses((status = 200, body = AttrInfo), (status = "default", body = ErrorResponse))
)]
pub async fn update(
    mut ctx: Ctx,
    InLibrary(library, slug): InLibrary<String>,
    Body(body): Body<UpdateAttr>,
) -> ApiResult<Json<AttrInfo>> {
    Ok(Json(attr::update(library, &slug, body, &mut ctx).await?))
}

/// Deletes an attribute that isn't built in, and everything said with it
#[utoipa::path(
    delete,
    path = "/library/{library_id}/attr/{slug}",
    tag = "Attribute",
    operation_id = "library_attr_delete",
    params(("library_id" = LibraryId, Path), ("slug" = String, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn delete(
    mut ctx: Ctx,
    InLibrary(library, slug): InLibrary<String>,
) -> ApiResult<StatusCode> {
    attr::delete(library, &slug, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
