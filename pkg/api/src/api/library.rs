use super::error::{ApiResult, Body, ErrorResponse, Params, PathId};
use crate::context::Ctx;
use crate::model::LibraryId;
use crate::page::{PageRef, Paged};
use crate::service::library::{
    self, CreateLibrary, ForkLibrary, LibraryInfo, ReplaceLibrary, UpdateLibrary,
};
use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchLibraries {
    /// Part of a name. Without it, every library, including those that can't be read.
    #[serde(default)]
    pub q: String,
}

/// Finds libraries
#[utoipa::path(
    get,
    path = "/library/search",
    tag = "Library",
    operation_id = "library_search",
    params(SearchLibraries, PageRef),
    responses((status = 200, body = Paged<LibraryInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    Params(search): Params<SearchLibraries>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<LibraryInfo>>> {
    Ok(Json(library::search(search.q, page, &ctx).await?))
}

/// Gets a library
#[utoipa::path(
    get,
    path = "/library/{library_id}",
    tag = "Library",
    operation_id = "library_get",
    params(("library_id" = LibraryId, Path)),
    responses((status = 200, body = LibraryInfo), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx, PathId(id): PathId<LibraryId>) -> ApiResult<Json<LibraryInfo>> {
    Ok(Json(library::get(id, &ctx).await?))
}

/// Creates an empty library
#[utoipa::path(
    post,
    path = "/library",
    tag = "Library",
    operation_id = "admin_library_create",
    request_body = CreateLibrary,
    responses((status = 200, body = LibraryInfo), (status = "default", body = ErrorResponse))
)]
pub async fn create(mut ctx: Ctx, Body(body): Body<CreateLibrary>) -> ApiResult<Json<LibraryInfo>> {
    Ok(Json(library::create(body, &mut ctx).await?))
}

/// Changes a library's name, its music folder, or whether it's the favorite. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/library/{library_id}",
    tag = "Library",
    operation_id = "admin_library_update",
    params(("library_id" = LibraryId, Path)),
    request_body = UpdateLibrary,
    responses((status = 200, body = LibraryInfo), (status = "default", body = ErrorResponse))
)]
pub async fn update(
    mut ctx: Ctx,
    PathId(id): PathId<LibraryId>,
    Body(body): Body<UpdateLibrary>,
) -> ApiResult<Json<LibraryInfo>> {
    Ok(Json(library::update(id, body, &mut ctx).await?))
}

/// Deletes a library. Its file moves to `library/.trash` on the server
#[utoipa::path(
    delete,
    path = "/library/{library_id}",
    tag = "Library",
    operation_id = "admin_library_delete",
    params(("library_id" = LibraryId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn delete(mut ctx: Ctx, PathId(id): PathId<LibraryId>) -> ApiResult<StatusCode> {
    library::delete(id, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Creates a library that starts as a copy of this one
#[utoipa::path(
    post,
    path = "/library/{library_id}/fork",
    tag = "Library",
    operation_id = "admin_library_fork",
    params(("library_id" = LibraryId, Path)),
    request_body = ForkLibrary,
    responses((status = 200, body = LibraryInfo), (status = "default", body = ErrorResponse))
)]
pub async fn fork(
    mut ctx: Ctx,
    PathId(id): PathId<LibraryId>,
    Body(body): Body<ForkLibrary>,
) -> ApiResult<Json<LibraryInfo>> {
    Ok(Json(library::fork(id, body, &mut ctx).await?))
}

/// Replaces everything in this library with a copy of what's in another
///
/// It keeps its id and its name. What it was moves to `library/.trash` on the server.
#[utoipa::path(
    post,
    path = "/library/{library_id}/replace_with",
    tag = "Library",
    operation_id = "admin_library_replace_with",
    params(("library_id" = LibraryId, Path)),
    request_body = ReplaceLibrary,
    responses((status = 200, body = LibraryInfo), (status = "default", body = ErrorResponse))
)]
pub async fn replace_with(
    mut ctx: Ctx,
    PathId(id): PathId<LibraryId>,
    Body(body): Body<ReplaceLibrary>,
) -> ApiResult<Json<LibraryInfo>> {
    Ok(Json(library::replace_with(id, body, &mut ctx).await?))
}

/// Looks at the library files again, after changing them by hand
#[utoipa::path(
    post,
    path = "/library/refresh",
    tag = "Library",
    operation_id = "admin_library_refresh",
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn refresh(mut ctx: Ctx) -> ApiResult<StatusCode> {
    library::refresh(&mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
