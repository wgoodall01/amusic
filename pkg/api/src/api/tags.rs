//! `/tags`: the vocabulary. Tags are things with handles; a tag's handle is what people
//! type, its name is what the UI shows. Implications say "X also means Y".

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use derepo::Model;
use derepo::sqlite::rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use super::nodes::give_handle;
use crate::ctx::Context;
use crate::model::queries::{self, with_prelude};
use crate::model::{Tag, TagId, TagImplication, TagImplicationId, normalize_handle};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TagInput {
    /// What people type. Normalised: "String Quartet" becomes `string_quartet`.
    #[schema(example = "string_quartet")]
    pub handle: String,
    /// What the UI shows. Defaults to the handle with spaces.
    #[schema(example = "string quartet")]
    pub name: Option<String>,
    /// form, genre, era, instrumentation, voice, performance, theme, role, meta.
    #[schema(example = "form")]
    pub category: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TagUpdate {
    #[schema(example = "string quartet")]
    pub name: String,
    #[schema(example = "form")]
    pub category: String,
    pub description: Option<String>,
}

/// A tag with its handles and its direct implications either way.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TagFull {
    pub tag: Tag,
    /// The first is the one shown; the rest are aliases.
    pub handles: Vec<String>,
    /// Tags this one directly implies.
    pub implies: Vec<Tag>,
    /// Tags that directly imply this one.
    pub implied_by: Vec<Tag>,
}

fn load_full(conn: &Connection, id: TagId) -> Result<Option<TagFull>, ApiError> {
    let Some(tag) = derepo::sqlite::try_get::<Tag>(id, conn)? else {
        return Ok(None);
    };
    let mut stmt = conn.prepare("SELECT handle FROM handle WHERE node_id = ?1 ORDER BY id")?;
    let handles = stmt
        .query_map([id.to_string()], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    let (implies, implied_by) = queries::tag_neighbours(conn, id)?;
    Ok(Some(TagFull {
        tag,
        handles,
        implies,
        implied_by,
    }))
}

fn validate_category(category: &str) -> Result<String, ApiError> {
    let c = category.trim();
    if c.is_empty() {
        return Err(ApiError::BadRequest("category must not be empty".into()));
    }
    Ok(c.to_owned())
}

/// Every tag, by category then name.
#[utoipa::path(
    get, path = "/tags", tag = "tags",
    responses((status = 200, body = Vec<Tag>), (status = 401, body = ErrorBody)),
)]
async fn list(ctx: Context) -> Result<Json<Vec<Tag>>, ApiError> {
    let tags = ctx
        .call(move |conn| -> Result<Vec<Tag>, ApiError> {
            Ok(queries::models(
                conn,
                derepo::sql!("SELECT * FROM tag ORDER BY category, name"),
            )?)
        })
        .await?;
    Ok(Json(tags))
}

/// Create a tag and its handle.
#[utoipa::path(
    post, path = "/tags", tag = "tags",
    request_body = TagInput,
    responses(
        (status = 201, body = TagFull),
        (status = 400, description = "Unusable handle or empty category", body = ErrorBody),
        (status = 409, description = "Handle taken", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn create(
    ctx: Context,
    Json(input): Json<TagInput>,
) -> Result<(StatusCode, Json<TagFull>), ApiError> {
    ctx.access.check_write("create a tag")?;
    let full = ctx
        .call(move |conn| -> Result<TagFull, ApiError> {
            let handle = normalize_handle(&input.handle)?;
            let category = validate_category(&input.category)?;
            let name = input
                .name
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| handle.replace('_', " "));
            let tx = conn.transaction()?;
            let tag = Tag {
                id: TagId::new(),
                name,
                category,
                description: input.description,
            };
            derepo::sqlite::save(&tag, &tx)?;
            give_handle(&tx, tag.id.into(), &handle)?;
            tx.commit()?;
            Ok(load_full(conn, tag.id)?.expect("just created"))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(full)))
}

/// One tag with its handles and implications. To look a tag up by handle, use `/nodes/{handle}`.
#[utoipa::path(
    get, path = "/tags/{id}", tag = "tags",
    params(("id" = TagId, Path)),
    responses((status = 200, body = TagFull), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn get(ctx: Context, Path(id): Path<TagId>) -> Result<Json<TagFull>, ApiError> {
    let full = ctx.call(move |conn| load_full(conn, id)).await?;
    full.map(Json).ok_or_else(|| ApiError::not_found("tag", id))
}

/// Replace a tag's name, category and description. Handles and implications have their own endpoints.
#[utoipa::path(
    put, path = "/tags/{id}", tag = "tags",
    params(("id" = TagId, Path)),
    request_body = TagUpdate,
    responses(
        (status = 200, body = TagFull),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn update(
    ctx: Context,
    Path(id): Path<TagId>,
    Json(input): Json<TagUpdate>,
) -> Result<Json<TagFull>, ApiError> {
    ctx.access.check_write("update a tag")?;
    if input.name.trim().is_empty() {
        return Err(ApiError::BadRequest("name must not be empty".into()));
    }
    let category = validate_category(&input.category)?;
    if Tag::try_get(id, &ctx).await?.is_none() {
        return Err(ApiError::not_found("tag", id));
    }
    let tag = Tag {
        id,
        name: input.name.trim().to_owned(),
        category,
        description: input.description,
    };
    derepo::save(&tag, &ctx).await?;
    let full = ctx.call(move |conn| load_full(conn, id)).await?;
    full.map(Json).ok_or_else(|| ApiError::not_found("tag", id))
}

/// Delete a tag and its handles. Refused while anything is tagged with it or an implication
/// mentions it.
#[utoipa::path(
    delete, path = "/tags/{id}", tag = "tags",
    params(("id" = TagId, Path)),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Still applied or implied", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn delete(ctx: Context, Path(id): Path<TagId>) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("delete a tag")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let tx = conn.transaction()?;
        if derepo::sqlite::try_get::<Tag>(id, &tx)?.is_none() {
            return Err(ApiError::not_found("tag", id));
        }
        queries::delete_node(&tx, id.into())?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Make `id` imply `implied`: everything tagged `id` is then also tagged `implied`. Idempotent.
/// Implications chain, so `string_quartet` → `chamber_music` → `classical` needs two calls.
#[utoipa::path(
    put, path = "/tags/{id}/implications/{implied}", tag = "tags",
    params(("id" = TagId, Path), ("implied" = TagId, Path, description = "The tag that `id` implies")),
    responses(
        (status = 200, description = "The implication (existing or new)", body = TagImplication),
        (status = 400, description = "Self-implication or a cycle", body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn imply(
    ctx: Context,
    Path((id, implied)): Path<(TagId, TagId)>,
) -> Result<Json<TagImplication>, ApiError> {
    ctx.access.check_write("add a tag implication")?;
    let row = ctx
        .call(move |conn| -> Result<TagImplication, ApiError> {
            if id == implied {
                return Err(ApiError::BadRequest("a tag cannot imply itself".into()));
            }
            for t in [id, implied] {
                if derepo::sqlite::try_get::<Tag>(t, conn)?.is_none() {
                    return Err(ApiError::not_found("tag", t));
                }
            }
            let cycle: Option<i64> = conn
                .query_row(
                    &with_prelude(
                        "SELECT 1 FROM tag_closure WHERE tag_id = ?1 AND implied_id = ?2",
                    ),
                    [implied.to_string(), id.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            if cycle.is_some() {
                return Err(ApiError::BadRequest(format!(
                    "{implied} already implies {id}; that would make a cycle"
                )));
            }
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM tag_implication WHERE tag_id = ?1 AND implied_tag_id = ?2",
                    [id.to_string(), implied.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(existing) = existing {
                let existing: TagImplicationId = existing
                    .parse()
                    .map_err(|e: derepo::ParseIdError| ApiError::Internal(e.into()))?;
                return Ok(TagImplication {
                    id: existing,
                    tag_id: id,
                    implied_tag_id: implied,
                });
            }
            let row = TagImplication {
                id: TagImplicationId::new(),
                tag_id: id,
                implied_tag_id: implied,
            };
            derepo::sqlite::save(&row, conn)?;
            Ok(row)
        })
        .await?;
    Ok(Json(row))
}

/// Remove a direct implication.
#[utoipa::path(
    delete, path = "/tags/{id}/implications/{implied}", tag = "tags",
    params(("id" = TagId, Path), ("implied" = TagId, Path)),
    responses(
        (status = 204, description = "Removed"),
        (status = 404, description = "No such direct implication", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn unimply(
    ctx: Context,
    Path((id, implied)): Path<(TagId, TagId)>,
) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("remove a tag implication")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let n = conn.execute(
            "DELETE FROM tag_implication WHERE tag_id = ?1 AND implied_tag_id = ?2",
            [id.to_string(), implied.to_string()],
        )?;
        if n == 0 {
            return Err(ApiError::NotFound(format!(
                "{id} does not directly imply {implied}"
            )));
        }
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .routes(routes!(list, create))
        .routes(routes!(get, update, delete))
        .routes(routes!(imply, unimply))
}
