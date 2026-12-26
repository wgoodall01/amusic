use super::error::{ApiResult, ErrorResponse, InLibrary, Params, PathId};
use crate::context::Ctx;
use crate::model::{CompId, LibraryId, RecId, TagId};
use crate::page::{PageRef, Paged};
use crate::service::rec::{self, RecDetail, RecFilter, RecInfo};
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
    /// Only what plays this, some of it, or something that it's part of.
    pub comp_id: Option<CompId>,
}

/// Finds recordings in a library, in alphabetical order by what they play, and then by date
#[utoipa::path(
    get,
    path = "/libraries/{library_id}/recs/search",
    tag = "Rec",
    operation_id = "searchRecs",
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
        comp_id: search.comp_id,
    };
    Ok(Json(rec::search(library, filter, page, &ctx).await?))
}

/// Gets a recording
#[utoipa::path(
    get,
    path = "/libraries/{library_id}/recs/{rec_id}",
    tag = "Rec",
    operation_id = "getRec",
    params(("library_id" = LibraryId, Path), ("rec_id" = RecId, Path)),
    responses((status = 200, body = RecDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx, InLibrary(library, id): InLibrary<RecId>) -> ApiResult<Json<RecDetail>> {
    Ok(Json(rec::get(library, id, &ctx).await?))
}
