//! `/recs`: single-record CRUD for recordings, plus `/full`.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use derepo::Model;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use crate::ctx::Context;
use crate::model::queries::{self, RecFull};
use crate::model::{Rec, RecId};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecInput {
    /// Performers and year: "Rattle / Berlin Philharmonic, 2002".
    #[schema(example = "Solti / Vienna Philharmonic, 1965")]
    pub name: String,
    pub description: Option<String>,
}

/// Create a rec. Its people are links, its facts are attributes, and its structure is its
/// spans, which are written separately.
#[utoipa::path(
    post, path = "/recs", tag = "recs",
    request_body = RecInput,
    responses(
        (status = 201, body = Rec),
        (status = 400, description = "Missing name", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn create(
    ctx: Context,
    Json(input): Json<RecInput>,
) -> Result<(StatusCode, Json<Rec>), ApiError> {
    ctx.access.check_write("create a rec")?;
    if input.name.trim().is_empty() {
        return Err(ApiError::BadRequest("name must not be empty".into()));
    }
    let rec = Rec {
        id: RecId::new(),
        name: input.name.trim().to_owned(),
        description: input.description,
    };
    derepo::save(&rec, &ctx).await?;
    Ok((StatusCode::CREATED, Json(rec)))
}

/// One rec, as stored.
#[utoipa::path(
    get, path = "/recs/{id}", tag = "recs",
    params(("id" = RecId, Path)),
    responses((status = 200, body = Rec), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn get(ctx: Context, Path(id): Path<RecId>) -> Result<Json<Rec>, ApiError> {
    Rec::try_get(id, &ctx)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("rec", id))
}

/// A rec with everything related: its details, its spans in playback order with theirs,
/// the media files they use, and every work its spans perform as a full tree.
#[utoipa::path(
    get, path = "/recs/{id}/full", tag = "recs",
    params(("id" = RecId, Path)),
    responses((status = 200, body = RecFull), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn full(ctx: Context, Path(id): Path<RecId>) -> Result<Json<RecFull>, ApiError> {
    let full = ctx
        .call(move |conn| -> Result<_, ApiError> { Ok(queries::rec_full(conn, id)?) })
        .await?;
    full.map(Json).ok_or_else(|| ApiError::not_found("rec", id))
}

/// Replace a rec's name and description.
#[utoipa::path(
    put, path = "/recs/{id}", tag = "recs",
    params(("id" = RecId, Path)),
    request_body = RecInput,
    responses(
        (status = 200, body = Rec),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn update(
    ctx: Context,
    Path(id): Path<RecId>,
    Json(input): Json<RecInput>,
) -> Result<Json<Rec>, ApiError> {
    ctx.access.check_write("update a rec")?;
    if input.name.trim().is_empty() {
        return Err(ApiError::BadRequest("name must not be empty".into()));
    }
    if Rec::try_get(id, &ctx).await?.is_none() {
        return Err(ApiError::not_found("rec", id));
    }
    let rec = Rec {
        id,
        name: input.name.trim().to_owned(),
        description: input.description,
    };
    derepo::save(&rec, &ctx).await?;
    Ok(Json(rec))
}

/// Delete a rec with its spans, handles, links, taggings and attributes. Media files stay.
#[utoipa::path(
    delete, path = "/recs/{id}", tag = "recs",
    params(("id" = RecId, Path)),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn delete(ctx: Context, Path(id): Path<RecId>) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("delete a rec")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let tx = conn.transaction()?;
        if derepo::sqlite::try_get::<Rec>(id, &tx)?.is_none() {
            return Err(ApiError::not_found("rec", id));
        }
        queries::delete_node(&tx, id.into())?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .routes(routes!(create))
        .routes(routes!(get, update, delete))
        .routes(routes!(full))
}
