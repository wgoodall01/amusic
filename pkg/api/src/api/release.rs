use super::error::{ApiResult, ErrorResponse, InLibrary, Params, PathId};
use crate::context::Ctx;
use crate::model::{LibraryId, ReleaseId, TagId};
use crate::page::{PageRef, Paged};
use crate::service::release::{self, ReleaseDetail, ReleaseFilter, ReleaseInfo};
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchReleases {
    /// Words from its name or its tags.
    #[serde(default)]
    pub q: String,
    /// Only what has this tag, or one that implies it.
    pub tag_id: Option<TagId>,
    /// With `tag_id`: only where the tag has this attribute, by its slug. Empty for tags without one.
    pub attr: Option<String>,
}

/// Finds releases in a library, in alphabetical order
#[utoipa::path(
    get,
    path = "/libraries/{library_id}/releases/search",
    tag = "Release",
    operation_id = "searchReleases",
    params(("library_id" = LibraryId, Path), SearchReleases, PageRef),
    responses((status = 200, body = Paged<ReleaseInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    PathId(library): PathId<LibraryId>,
    Params(search): Params<SearchReleases>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<ReleaseInfo>>> {
    let filter = ReleaseFilter {
        q: search.q,
        tag_id: search.tag_id,
        attr: search.attr,
    };
    Ok(Json(release::search(library, filter, page, &ctx).await?))
}

/// Gets a release
#[utoipa::path(
    get,
    path = "/libraries/{library_id}/releases/{release_id}",
    tag = "Release",
    operation_id = "getRelease",
    params(("library_id" = LibraryId, Path), ("release_id" = ReleaseId, Path)),
    responses((status = 200, body = ReleaseDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(
    ctx: Ctx,
    InLibrary(library, id): InLibrary<ReleaseId>,
) -> ApiResult<Json<ReleaseDetail>> {
    Ok(Json(release::get(library, id, &ctx).await?))
}
