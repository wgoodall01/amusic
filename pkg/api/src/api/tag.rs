use super::error::{ApiResult, ErrorResponse, InLibrary, Params, PathId};
use crate::context::Ctx;
use crate::model::{LibraryId, TagId};
use crate::page::{PageRef, Paged};
use crate::service::tag::{self, TagDetail, TagFilter, TagInfo};
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchTags {
    /// Words from its name.
    #[serde(default)]
    pub q: String,
    /// What it is: `person`, `genre`. Empty for tags without a kind.
    pub kind: Option<String>,
    /// Only what's used with this attribute, by its slug: `composer`.
    pub attr: Option<String>,
}

/// Finds tags in a library, in alphabetical order, people by their last names
#[utoipa::path(
    get,
    path = "/library/{library_id}/tag/search",
    tag = "Tag",
    operation_id = "library_tag_search",
    params(("library_id" = LibraryId, Path), SearchTags, PageRef),
    responses((status = 200, body = Paged<TagInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    PathId(library): PathId<LibraryId>,
    Params(search): Params<SearchTags>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<TagInfo>>> {
    let filter = TagFilter {
        q: search.q,
        kind: search.kind,
        attr: search.attr,
    };
    Ok(Json(tag::search(library, filter, page, &ctx).await?))
}

/// Gets a tag
#[utoipa::path(
    get,
    path = "/library/{library_id}/tag/{tag_id}",
    tag = "Tag",
    operation_id = "library_tag_get",
    params(("library_id" = LibraryId, Path), ("tag_id" = TagId, Path)),
    responses((status = 200, body = TagDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx, InLibrary(library, id): InLibrary<TagId>) -> ApiResult<Json<TagDetail>> {
    Ok(Json(tag::get(library, id, &ctx).await?))
}
