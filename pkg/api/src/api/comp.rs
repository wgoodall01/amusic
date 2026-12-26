use super::error::{ApiResult, ErrorResponse, InLibrary, Params, PathId};
use crate::context::Ctx;
use crate::model::{CompId, LibraryId, TagId};
use crate::page::{PageRef, Paged};
use crate::service::comp::{self, CompDetail, CompFilter, CompInfo};
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchComps {
    /// Words from its name, its tags, its searchable attributes, or those of what it's part of.
    /// Without it or a tag, only whole works.
    #[serde(default)]
    pub q: String,
    /// Only what has this tag, or one that implies it.
    pub tag_id: Option<TagId>,
    /// With `tag_id`: only where the tag has this attribute, by its slug. Empty for tags without one.
    pub attr: Option<String>,
}

/// Finds compositions in a library, in alphabetical order by composer and name
#[utoipa::path(
    get,
    path = "/libraries/{library_id}/comps/search",
    tag = "Comp",
    operation_id = "searchComps",
    params(("library_id" = LibraryId, Path), SearchComps, PageRef),
    responses((status = 200, body = Paged<CompInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    PathId(library): PathId<LibraryId>,
    Params(search): Params<SearchComps>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<CompInfo>>> {
    let filter = CompFilter {
        q: search.q,
        tag_id: search.tag_id,
        attr: search.attr,
    };
    Ok(Json(comp::search(library, filter, page, &ctx).await?))
}

/// Gets a composition
#[utoipa::path(
    get,
    path = "/libraries/{library_id}/comps/{comp_id}",
    tag = "Comp",
    operation_id = "getComp",
    params(("library_id" = LibraryId, Path), ("comp_id" = CompId, Path)),
    responses((status = 200, body = CompDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(
    ctx: Ctx,
    InLibrary(library, id): InLibrary<CompId>,
) -> ApiResult<Json<CompDetail>> {
    Ok(Json(comp::get(library, id, &ctx).await?))
}
