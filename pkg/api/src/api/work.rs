use super::error::{ApiResult, ErrorResponse, InLibrary, Params, PathId};
use crate::context::Ctx;
use crate::model::{LibraryId, TagId, WorkId};
use crate::page::{PageRef, Paged};
use crate::service::related::{self, Related};
use crate::service::work::{self, WorkDetail, WorkFilter, WorkInfo};
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchWorks {
    /// Words from its name, its tags, its searchable attributes, or those of what it's part of.
    /// Without it or a tag, only whole works.
    #[serde(default)]
    pub q: String,
    /// Only what has this tag, or one that implies it.
    pub tag_id: Option<TagId>,
    /// With `tag_id`: only where the tag has this attribute, by its slug. Empty for tags without one.
    pub attr: Option<String>,
}

/// Finds works in a library, in alphabetical order by composer and name
#[utoipa::path(
    get,
    path = "/library/{library_id}/work/search",
    tag = "Work",
    operation_id = "library_work_search",
    params(("library_id" = LibraryId, Path), SearchWorks, PageRef),
    responses((status = 200, body = Paged<WorkInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    ctx: Ctx,
    PathId(library): PathId<LibraryId>,
    Params(search): Params<SearchWorks>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<WorkInfo>>> {
    let filter = WorkFilter {
        q: search.q,
        tag_id: search.tag_id,
        attr: search.attr,
    };
    Ok(Json(work::search(library, filter, page, &ctx).await?))
}

/// Gets a work
#[utoipa::path(
    get,
    path = "/library/{library_id}/work/{work_id}",
    tag = "Work",
    operation_id = "library_work_get",
    params(("library_id" = LibraryId, Path), ("work_id" = WorkId, Path)),
    responses((status = 200, body = WorkDetail), (status = "default", body = ErrorResponse))
)]
pub async fn get(
    ctx: Ctx,
    InLibrary(library, id): InLibrary<WorkId>,
) -> ApiResult<Json<WorkDetail>> {
    Ok(Json(work::get(library, id, &ctx).await?))
}

/// Gets what a work has to do with, for a menu that leads there
#[utoipa::path(
    get,
    path = "/library/{library_id}/work/{work_id}/related",
    tag = "Work",
    operation_id = "library_work_related_get",
    params(("library_id" = LibraryId, Path), ("work_id" = WorkId, Path)),
    responses((status = 200, body = Related), (status = "default", body = ErrorResponse))
)]
pub async fn related(
    ctx: Ctx,
    InLibrary(library, id): InLibrary<WorkId>,
) -> ApiResult<Json<Related>> {
    Ok(Json(related::of_work(library, id, &ctx).await?))
}
