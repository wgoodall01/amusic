use super::error::{ApiResult, ErrorResponse, InLibrary, Params, PathId};
use crate::context::Ctx;
use crate::model::{LibraryId, RecId, TagId};
use crate::page::{PageRef, Paged};
use crate::service::rec::{self, RecDetail, RecFilter, RecInfo};
use crate::service::related::{self, Related};
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchRecs {
    /// Words from its name, its tags, or what it plays.
    #[serde(default)]
    pub q: String,
    /// Only what has this tag, or one that implies it.
    pub tag_id: Option<TagId>,
    /// With `tag_id`: only where the tag has this attribute, by its slug. Empty for tags without one.
    pub attr: Option<String>,
}

/// Finds recordings in a library, such as albums, in alphabetical order. Parts and tracks have to match by
/// their own name or tags
#[utoipa::path(
    get,
    path = "/library/{library_id}/rec/search",
    tag = "Rec",
    operation_id = "library_rec_search",
    params(("library_id" = LibraryId, Path), SearchRecs, PageRef),
    responses((status = 200, body = Paged<RecInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    PathId(library): PathId<LibraryId>,
    Params(search): Params<SearchRecs>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<RecInfo>>> {
    let filter = RecFilter {
        q: search.q,
        tag_id: search.tag_id,
        attr: search.attr,
    };
    Ok(Json(rec::search(library, filter, page, &ctx).await?))
}

/// Gets a recording, with all its parts and tracks
#[utoipa::path(
    get,
    path = "/library/{library_id}/rec/{rec_id}",
    tag = "Rec",
    operation_id = "library_rec_get",
    params(("library_id" = LibraryId, Path), ("rec_id" = RecId, Path)),
    responses((status = 200, body = RecDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx, InLibrary(library, id): InLibrary<RecId>) -> ApiResult<Json<RecDetail>> {
    Ok(Json(rec::get(library, id, &ctx).await?))
}

/// Gets what a recording has to do with, for a menu that leads there
#[utoipa::path(
    get,
    path = "/library/{library_id}/rec/{rec_id}/related",
    tag = "Rec",
    operation_id = "library_rec_related_get",
    params(("library_id" = LibraryId, Path), ("rec_id" = RecId, Path)),
    responses((status = 200, body = Related), (status = "default", body = ErrorResponse))
)]
pub async fn related(
    ctx: Ctx,
    InLibrary(library, id): InLibrary<RecId>,
) -> ApiResult<Json<Related>> {
    Ok(Json(related::of_rec(library, id, &ctx).await?))
}
