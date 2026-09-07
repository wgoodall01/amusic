//! `/links`: directed edges between things.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use derepo::sqlite::rusqlite::Connection;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use crate::ctx::Context;
use crate::model::queries::{self, NodeRef};
use crate::model::{Link, LinkId, NodeId, validate_snake};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LinkInput {
    /// Lower snake case: `composed_by`, `words_by`, `arranged_by`, `dedicated_to`,
    /// `arrangement_of`, `performed_by`, `soloist`, `sung_by`, `conducted_by`, `led_by`,
    /// `narrated_by`, `member_of`, `same_performance_as`, …
    #[schema(example = "conducted_by")]
    pub kind: String,
    /// The thing the link is on (the rec, the comp, the member).
    pub on_id: NodeId,
    /// The thing the link points to (the conductor, the composer, the group).
    pub to_id: NodeId,
    /// Instrument, voice type, or "character (voice type)". Part of the link's identity.
    #[schema(example = "Brünnhilde (soprano)")]
    pub label: Option<String>,
    /// Billing order among the `on` thing's links of this kind.
    pub sort_order: Option<String>,
}

/// A link with both ends resolved.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LinkFull {
    pub link: Link,
    pub on: NodeRef,
    pub to: NodeRef,
}

fn load_full(conn: &Connection, link: Link) -> Result<LinkFull, ApiError> {
    let ends = queries::node_refs(conn, [&link.on_id, &link.to_id])?;
    let end = |id: NodeId| {
        ends.get(&id).cloned().unwrap_or(NodeRef {
            id,
            kind: id.kind(),
            name: None,
            handle: None,
        })
    };
    Ok(LinkFull {
        on: end(link.on_id),
        to: end(link.to_id),
        link,
    })
}

fn validate(conn: &Connection, input: &LinkInput) -> Result<(), ApiError> {
    validate_snake(&input.kind, "link kind")?;
    if input.on_id == input.to_id {
        return Err(ApiError::BadRequest("a thing cannot link to itself".into()));
    }
    for id in [input.on_id, input.to_id] {
        if !queries::exists(conn, id)? {
            return Err(ApiError::BadRequest(format!("no {} {id}", id.kind())));
        }
    }
    Ok(())
}

fn build(id: LinkId, input: LinkInput) -> Link {
    Link {
        id,
        kind: input.kind,
        on_id: input.on_id,
        to_id: input.to_id,
        label: input
            .label
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty()),
        sort_order: input.sort_order,
    }
}

/// Create a link. The same kind, ends and label can only exist once.
#[utoipa::path(
    post, path = "/links", tag = "links",
    request_body = LinkInput,
    responses(
        (status = 201, body = LinkFull),
        (status = 400, description = "Bad kind, self-link, or unknown end", body = ErrorBody),
        (status = 409, description = "That link already exists", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn create(
    ctx: Context,
    Json(input): Json<LinkInput>,
) -> Result<(StatusCode, Json<LinkFull>), ApiError> {
    ctx.access.check_write("create a link")?;
    let full = ctx
        .call(move |conn| -> Result<LinkFull, ApiError> {
            validate(conn, &input)?;
            let link = build(LinkId::new(), input);
            derepo::sqlite::save(&link, conn)?;
            load_full(conn, link)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(full)))
}

/// One link with both ends.
#[utoipa::path(
    get, path = "/links/{id}", tag = "links",
    params(("id" = LinkId, Path)),
    responses((status = 200, body = LinkFull), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn get(ctx: Context, Path(id): Path<LinkId>) -> Result<Json<LinkFull>, ApiError> {
    let full = ctx
        .call(move |conn| -> Result<Option<LinkFull>, ApiError> {
            match derepo::sqlite::try_get::<Link>(id, conn)? {
                Some(link) => Ok(Some(load_full(conn, link)?)),
                None => Ok(None),
            }
        })
        .await?;
    full.map(Json)
        .ok_or_else(|| ApiError::not_found("link", id))
}

/// Replace a link's kind, ends, label and sort order.
#[utoipa::path(
    put, path = "/links/{id}", tag = "links",
    params(("id" = LinkId, Path)),
    request_body = LinkInput,
    responses(
        (status = 200, body = LinkFull),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn update(
    ctx: Context,
    Path(id): Path<LinkId>,
    Json(input): Json<LinkInput>,
) -> Result<Json<LinkFull>, ApiError> {
    ctx.access.check_write("update a link")?;
    let full = ctx
        .call(move |conn| -> Result<LinkFull, ApiError> {
            if derepo::sqlite::try_get::<Link>(id, conn)?.is_none() {
                return Err(ApiError::not_found("link", id));
            }
            validate(conn, &input)?;
            let link = build(id, input);
            derepo::sqlite::save(&link, conn)?;
            load_full(conn, link)
        })
        .await?;
    Ok(Json(full))
}

/// Delete a link.
#[utoipa::path(
    delete, path = "/links/{id}", tag = "links",
    params(("id" = LinkId, Path)),
    responses((status = 204, description = "Deleted"), (status = 404, body = ErrorBody), (status = 403, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn delete(ctx: Context, Path(id): Path<LinkId>) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("delete a link")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let n = conn.execute("DELETE FROM link WHERE id = ?1", [id.to_string()])?;
        if n == 0 {
            return Err(ApiError::not_found("link", id));
        }
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .routes(routes!(create))
        .routes(routes!(get, update, delete))
}
