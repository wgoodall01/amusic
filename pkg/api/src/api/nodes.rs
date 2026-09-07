//! `/nodes`: anything by id or handle. Lookup, full detail, and the per-thing views of
//! tags, links, attributes and handles, plus applying tags and giving handles.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use derepo::sqlite::rusqlite::OptionalExtension;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use crate::ctx::Context;
use crate::model::queries::{
    self, EffectiveAttribute, EffectiveTag, LinkView, NodeDetail, NodeRef,
};
use crate::model::{Handle, HandleId, NodeId, Tagging, TaggingId, normalize_handle};

/// Look a thing up by id or handle.
///
/// Handles are normalised first, so `Mahler` and `mahler` both work. Use this to turn a
/// handle into an id, or to learn what kind of thing an id is.
#[utoipa::path(
    get, path = "/nodes/{term}", tag = "nodes",
    params(("term" = String, Path, description = "An id (`cmp_…`, `psn_…`, …) or a handle (`mahler`)", example = "mahler")),
    responses(
        (status = 200, body = NodeRef),
        (status = 404, description = "Nothing has that id or handle", body = ErrorBody),
        (status = 401, body = ErrorBody),
    ),
)]
async fn lookup(ctx: Context, Path(term): Path<String>) -> Result<Json<NodeRef>, ApiError> {
    let t = term.clone();
    let found = ctx.call(move |conn| queries::resolve(conn, &t)).await?;
    found
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("nothing is called {term:?}")))
}

/// Everything attached to a thing: handles, effective tags, effective attributes, links.
#[utoipa::path(
    get, path = "/nodes/{id}/detail", tag = "nodes",
    params(("id" = NodeId, Path)),
    responses((status = 200, body = NodeDetail), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn detail(ctx: Context, Path(id): Path<NodeId>) -> Result<Json<NodeDetail>, ApiError> {
    Ok(Json(load_detail(&ctx, id).await?))
}

async fn load_detail(ctx: &Context, id: NodeId) -> Result<NodeDetail, ApiError> {
    ctx.call(move |conn| -> Result<NodeDetail, ApiError> {
        if !queries::exists(conn, id)? {
            return Err(ApiError::not_found(id.kind().as_str(), id));
        }
        Ok(queries::detail(conn, id)?)
    })
    .await
}

/// The tags a thing effectively carries: its own, inherited ones, and implied ones.
#[utoipa::path(
    get, path = "/nodes/{id}/tags", tag = "tags",
    params(("id" = NodeId, Path)),
    responses((status = 200, body = Vec<EffectiveTag>), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn tags(ctx: Context, Path(id): Path<NodeId>) -> Result<Json<Vec<EffectiveTag>>, ApiError> {
    Ok(Json(load_detail(&ctx, id).await?.tags))
}

/// The links of a thing and of what it knows about.
#[utoipa::path(
    get, path = "/nodes/{id}/links", tag = "links",
    params(("id" = NodeId, Path)),
    responses((status = 200, body = Vec<LinkView>), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn links(ctx: Context, Path(id): Path<NodeId>) -> Result<Json<Vec<LinkView>>, ApiError> {
    Ok(Json(load_detail(&ctx, id).await?.links))
}

/// The attributes a thing effectively has: its own values, else inherited ones.
#[utoipa::path(
    get, path = "/nodes/{id}/attributes", tag = "attributes",
    params(("id" = NodeId, Path)),
    responses((status = 200, body = Vec<EffectiveAttribute>), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn attributes(
    ctx: Context,
    Path(id): Path<NodeId>,
) -> Result<Json<Vec<EffectiveAttribute>>, ApiError> {
    Ok(Json(load_detail(&ctx, id).await?.attributes))
}

/// Resolve a `{tag}` path segment, an id or a handle, to a tag.
fn resolve_tag(
    conn: &derepo::sqlite::rusqlite::Connection,
    term: &str,
) -> Result<crate::model::TagId, ApiError> {
    let found = queries::resolve(conn, term)?
        .ok_or_else(|| ApiError::NotFound(format!("no tag {term:?}")))?;
    match found.id {
        NodeId::Tag(id) => Ok(id),
        other => Err(ApiError::BadRequest(format!(
            "{term:?} is a {}, not a tag",
            other.kind()
        ))),
    }
}

/// Tag a thing. Idempotent: tagging twice is fine.
#[utoipa::path(
    put, path = "/nodes/{id}/tags/{tag}", tag = "tags",
    params(("id" = NodeId, Path), ("tag" = String, Path, description = "The tag's id or handle", example = "symphony")),
    responses(
        (status = 200, description = "The tagging (existing or new)", body = Tagging),
        (status = 400, description = "Not a tag", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn tag(
    ctx: Context,
    Path((id, tag)): Path<(NodeId, String)>,
) -> Result<Json<Tagging>, ApiError> {
    ctx.access.check_write("tag a thing")?;
    let tagging = ctx
        .call(move |conn| -> Result<Tagging, ApiError> {
            if !queries::exists(conn, id)? {
                return Err(ApiError::not_found(id.kind().as_str(), id));
            }
            let tag_id = resolve_tag(conn, &tag)?;
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM tagging WHERE node_id = ?1 AND tag_id = ?2",
                    [id.to_string(), tag_id.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(existing) = existing {
                let existing: TaggingId = existing
                    .parse()
                    .map_err(|e: derepo::ParseIdError| ApiError::Internal(e.into()))?;
                return Ok(Tagging {
                    id: existing,
                    node_id: id,
                    tag_id,
                });
            }
            let tagging = Tagging {
                id: TaggingId::new(),
                node_id: id,
                tag_id,
            };
            derepo::sqlite::save(&tagging, conn)?;
            Ok(tagging)
        })
        .await?;
    Ok(Json(tagging))
}

/// Remove a tag from a thing. Only a directly applied tag can be removed; inherited and
/// implied tags come from elsewhere.
#[utoipa::path(
    delete, path = "/nodes/{id}/tags/{tag}", tag = "tags",
    params(("id" = NodeId, Path), ("tag" = String, Path, description = "The tag's id or handle")),
    responses(
        (status = 204, description = "Removed"),
        (status = 404, description = "The thing does not carry that tag directly", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn untag(
    ctx: Context,
    Path((id, tag)): Path<(NodeId, String)>,
) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("untag a thing")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let tag_id = resolve_tag(conn, &tag)?;
        let n = conn.execute(
            "DELETE FROM tagging WHERE node_id = ?1 AND tag_id = ?2",
            [id.to_string(), tag_id.to_string()],
        )?;
        if n == 0 {
            return Err(ApiError::NotFound(format!(
                "{id} is not tagged {tag_id} directly"
            )));
        }
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct HandleInput {
    /// Normalised before use: "Strauss, Richard" becomes `strauss_richard`.
    #[schema(example = "mahler")]
    pub handle: String,
}

/// Give a thing a handle. A thing may have several; the first is the one shown, the
/// rest are aliases. A handle belongs to one thing across every kind.
#[utoipa::path(
    post, path = "/nodes/{id}/handles", tag = "nodes",
    params(("id" = NodeId, Path)),
    request_body = HandleInput,
    responses(
        (status = 201, body = Handle),
        (status = 400, description = "Unusable handle", body = ErrorBody),
        (status = 409, description = "Handle taken by another thing", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn add_handle(
    ctx: Context,
    Path(id): Path<NodeId>,
    Json(input): Json<HandleInput>,
) -> Result<(StatusCode, Json<Handle>), ApiError> {
    ctx.access.check_write("add a handle")?;
    let handle = ctx
        .call(move |conn| -> Result<Handle, ApiError> {
            if !queries::exists(conn, id)? {
                return Err(ApiError::not_found(id.kind().as_str(), id));
            }
            give_handle(conn, id, &input.handle)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(handle)))
}

/// Normalise and store a handle for a thing. Shared with tag creation. Returns the existing
/// row if the thing already has that handle; 409 if another thing does.
pub(crate) fn give_handle(
    conn: &derepo::sqlite::rusqlite::Connection,
    id: NodeId,
    raw: &str,
) -> Result<Handle, ApiError> {
    let handle = normalize_handle(raw)?;
    let taken: Option<(String, String)> = conn
        .query_row(
            "SELECT id, node_id FROM handle WHERE handle = ?1",
            [&handle],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((hid, owner)) = taken {
        if owner == id.to_string() {
            let hid: HandleId = hid
                .parse()
                .map_err(|e: derepo::ParseIdError| ApiError::Internal(e.into()))?;
            return Ok(Handle {
                id: hid,
                handle,
                node_id: id,
            });
        }
        let owner = queries::resolve(conn, &owner)?;
        let who = owner
            .map(|o| format!("{} {} ({})", o.kind, o.id, o.name.unwrap_or_default()))
            .unwrap_or_else(|| "another thing".into());
        return Err(ApiError::Conflict(format!(
            "handle {handle} is already taken by {who}"
        )));
    }
    let row = Handle {
        id: HandleId::new(),
        handle,
        node_id: id,
    };
    derepo::sqlite::save(&row, conn)?;
    Ok(row)
}

/// Take a handle away from a thing.
#[utoipa::path(
    delete, path = "/nodes/{id}/handles/{handle}", tag = "nodes",
    params(("id" = NodeId, Path), ("handle" = String, Path)),
    responses(
        (status = 204, description = "Removed"),
        (status = 404, description = "The thing does not have that handle", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn remove_handle(
    ctx: Context,
    Path((id, handle)): Path<(NodeId, String)>,
) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("remove a handle")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let normalised = normalize_handle(&handle)?;
        let n = conn.execute(
            "DELETE FROM handle WHERE node_id = ?1 AND handle = ?2",
            [id.to_string(), normalised.clone()],
        )?;
        if n == 0 {
            return Err(ApiError::NotFound(format!(
                "{id} has no handle {normalised}"
            )));
        }
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .routes(routes!(lookup))
        .routes(routes!(detail))
        .routes(routes!(tags))
        .routes(routes!(links))
        .routes(routes!(attributes))
        .routes(routes!(tag, untag))
        .routes(routes!(add_handle))
        .routes(routes!(remove_handle))
}
