//! `/comps`: single-record CRUD for pieces of music, plus `/full`.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use derepo::Model;
use derepo::sqlite::rusqlite::Connection;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use crate::ctx::Context;
use crate::model::queries::{self, CompFull};
use crate::model::{Comp, CompId};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CompInput {
    /// The containing comp. Null for a work.
    pub parent_id: Option<CompId>,
    /// Position among siblings. Required when `parent_id` is set; must differ from the
    /// siblings' (a fractional-indexing key such as `a0`, `a1`, `a0V`).
    #[schema(example = "a0")]
    pub sort_order: Option<String>,
    /// Canonical title in the original language. Catalogue numbers, keys and nicknames go
    /// in attributes, not here.
    #[schema(example = "Kreisleriana")]
    pub name: String,
    pub description: Option<String>,
}

fn validate(conn: &Connection, id: CompId, input: &CompInput) -> Result<(), ApiError> {
    if input.name.trim().is_empty() {
        return Err(ApiError::BadRequest("name must not be empty".into()));
    }
    match (&input.parent_id, &input.sort_order) {
        (Some(_), None) => {
            return Err(ApiError::BadRequest(
                "a comp with a parent needs a sort_order".into(),
            ));
        }
        (Some(parent), Some(_)) => {
            if *parent == id {
                return Err(ApiError::BadRequest(
                    "a comp cannot be its own parent".into(),
                ));
            }
            if derepo::sqlite::try_get::<Comp>(*parent, conn)?.is_none() {
                return Err(ApiError::BadRequest(format!(
                    "parent comp {parent} does not exist"
                )));
            }
            if queries::comp_subtree(conn, id)?
                .iter()
                .any(|c| c.id == *parent)
            {
                return Err(ApiError::BadRequest(format!(
                    "{parent} is below {id}; that would make a cycle"
                )));
            }
        }
        (None, _) => {}
    }
    Ok(())
}

/// Create a comp: a work (no parent) or a part of one.
#[utoipa::path(
    post, path = "/comps", tag = "comps",
    request_body = CompInput,
    responses(
        (status = 201, body = Comp),
        (status = 400, description = "Missing name, missing sort_order, or unknown parent", body = ErrorBody),
        (status = 409, description = "A sibling already has that sort_order", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn create(
    ctx: Context,
    Json(input): Json<CompInput>,
) -> Result<(StatusCode, Json<Comp>), ApiError> {
    ctx.access.check_write("create a comp")?;
    let comp = ctx
        .call(move |conn| -> Result<Comp, ApiError> {
            let id = CompId::new();
            validate(conn, id, &input)?;
            let comp = Comp {
                id,
                parent_id: input.parent_id,
                sort_order: input.sort_order,
                name: input.name.trim().to_owned(),
                description: input.description,
            };
            derepo::sqlite::save(&comp, conn)?;
            Ok(comp)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(comp)))
}

/// One comp, as stored.
#[utoipa::path(
    get, path = "/comps/{id}", tag = "comps",
    params(("id" = CompId, Path)),
    responses((status = 200, body = Comp), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn get(ctx: Context, Path(id): Path<CompId>) -> Result<Json<Comp>, ApiError> {
    Comp::try_get(id, &ctx)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("comp", id))
}

/// A comp with everything related: its place in its work, its whole subtree with details,
/// and every rec that performs it, a part of it, or a whole it belongs to, each with spans
/// and media.
#[utoipa::path(
    get, path = "/comps/{id}/full", tag = "comps",
    params(("id" = CompId, Path)),
    responses((status = 200, body = CompFull), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn full(ctx: Context, Path(id): Path<CompId>) -> Result<Json<CompFull>, ApiError> {
    let full = ctx
        .call(move |conn| -> Result<_, ApiError> { Ok(queries::comp_full(conn, id)?) })
        .await?;
    full.map(Json)
        .ok_or_else(|| ApiError::not_found("comp", id))
}

/// Replace a comp's fields. Moving it under another parent is allowed; making a cycle is not.
#[utoipa::path(
    put, path = "/comps/{id}", tag = "comps",
    params(("id" = CompId, Path)),
    request_body = CompInput,
    responses(
        (status = 200, body = Comp),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn update(
    ctx: Context,
    Path(id): Path<CompId>,
    Json(input): Json<CompInput>,
) -> Result<Json<Comp>, ApiError> {
    ctx.access.check_write("update a comp")?;
    let comp = ctx
        .call(move |conn| -> Result<Comp, ApiError> {
            if derepo::sqlite::try_get::<Comp>(id, conn)?.is_none() {
                return Err(ApiError::not_found("comp", id));
            }
            validate(conn, id, &input)?;
            let comp = Comp {
                id,
                parent_id: input.parent_id,
                sort_order: input.sort_order,
                name: input.name.trim().to_owned(),
                description: input.description,
            };
            derepo::sqlite::save(&comp, conn)?;
            Ok(comp)
        })
        .await?;
    Ok(Json(comp))
}

/// Delete a comp, its parts, and their handles, links, taggings and attributes. Refused
/// while any span performs the comp or one of its parts.
#[utoipa::path(
    delete, path = "/comps/{id}", tag = "comps",
    params(("id" = CompId, Path)),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Still performed by some span", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn delete(ctx: Context, Path(id): Path<CompId>) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("delete a comp")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let tx = conn.transaction()?;
        if derepo::sqlite::try_get::<Comp>(id, &tx)?.is_none() {
            return Err(ApiError::not_found("comp", id));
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
