//! `GET /search`: the query language over tags, links and attributes.

use axum::Json;
use axum::extract::Query;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use crate::ctx::Context;
use crate::model::NodeKind;
use crate::model::queries::NodeRef;
use crate::services::query::{self, Clause, SearchError};

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct SearchParams {
    /// The query: space-separated terms. Handles, `key=value` attributes (quote multi-word
    /// values: `key="E minor"`; also `!=` `<` `>` `<=` `>=`), and `-term` negations.
    #[param(example = "wagner solti")]
    pub q: String,
    /// Search only this kind of thing. Default: comps, recs, people and groups.
    pub kind: Option<NodeKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchResponse {
    /// How the query was read, term by term.
    pub clauses: Vec<Clause>,
    /// Matching things, by kind then name.
    pub results: Vec<NodeRef>,
}

/// Search things by their tags, links and attributes.
///
/// A thing matches a handle term if it is that thing, is part of it, performs it, or is linked
/// to it; it matches a tag's handle if it carries that tag (directly, by inheritance, or by
/// implication). `wagner solti` is recordings of Wagner conducted by Solti. Names and
/// descriptions are not searched.
#[utoipa::path(
    get, path = "/search", tag = "search",
    params(SearchParams),
    responses(
        (status = 200, body = SearchResponse),
        (status = 400, description = "Empty query or unknown handle", body = ErrorBody),
        (status = 401, body = ErrorBody),
    ),
)]
async fn search(
    ctx: Context,
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchResponse>, ApiError> {
    let clauses = query::parse(&params.q);
    let q = params.q.clone();
    let results = ctx
        .call(move |conn| -> Result<_, ApiError> { Ok(query::search(conn, &q, params.kind)?) })
        .await?
        .map_err(|e| match e {
            SearchError::Empty => ApiError::BadRequest("empty query".into()),
            other => ApiError::BadRequest(other.to_string()),
        })?;
    Ok(Json(SearchResponse { clauses, results }))
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new().routes(routes!(search))
}
