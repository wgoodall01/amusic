//! `/attributes`: `key=value` facts on things.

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
use crate::model::queries;
use crate::model::{Attribute, AttributeId, NodeId, validate_snake};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AttributeInput {
    pub node_id: NodeId,
    /// Lower snake case: `key`, `opus`, `catalog`, `composed`, `recorded`, `label`, `language`, …
    #[schema(example = "key")]
    pub key: String,
    #[schema(example = "E minor")]
    pub value: String,
}

fn validate(conn: &Connection, input: &AttributeInput) -> Result<(String, String), ApiError> {
    validate_snake(&input.key, "attribute key")?;
    let value = input.value.trim();
    if value.is_empty() {
        return Err(ApiError::BadRequest("value must not be empty".into()));
    }
    if !queries::exists(conn, input.node_id)? {
        return Err(ApiError::BadRequest(format!(
            "no {} {}",
            input.node_id.kind(),
            input.node_id
        )));
    }
    Ok((input.key.clone(), value.to_owned()))
}

/// Set an attribute on a thing. A thing may hold several values for one key; the same
/// key and value twice is refused.
#[utoipa::path(
    post, path = "/attributes", tag = "attributes",
    request_body = AttributeInput,
    responses(
        (status = 201, body = Attribute),
        (status = 400, description = "Bad key, empty value, or unknown thing", body = ErrorBody),
        (status = 409, description = "That key=value is already on the thing", body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn create(
    ctx: Context,
    Json(input): Json<AttributeInput>,
) -> Result<(StatusCode, Json<Attribute>), ApiError> {
    ctx.access.check_write("set an attribute")?;
    let attribute = ctx
        .call(move |conn| -> Result<Attribute, ApiError> {
            let (key, value) = validate(conn, &input)?;
            let attribute = Attribute {
                id: AttributeId::new(),
                node_id: input.node_id,
                key,
                value,
            };
            derepo::sqlite::save(&attribute, conn)?;
            Ok(attribute)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(attribute)))
}

/// One attribute.
#[utoipa::path(
    get, path = "/attributes/{id}", tag = "attributes",
    params(("id" = AttributeId, Path)),
    responses((status = 200, body = Attribute), (status = 404, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn get(ctx: Context, Path(id): Path<AttributeId>) -> Result<Json<Attribute>, ApiError> {
    Attribute::try_get(id, &ctx)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("attribute", id))
}

/// Replace an attribute's thing, key and value.
#[utoipa::path(
    put, path = "/attributes/{id}", tag = "attributes",
    params(("id" = AttributeId, Path)),
    request_body = AttributeInput,
    responses(
        (status = 200, body = Attribute),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 401, body = ErrorBody),
    ),
)]
async fn update(
    ctx: Context,
    Path(id): Path<AttributeId>,
    Json(input): Json<AttributeInput>,
) -> Result<Json<Attribute>, ApiError> {
    ctx.access.check_write("update an attribute")?;
    let attribute = ctx
        .call(move |conn| -> Result<Attribute, ApiError> {
            if derepo::sqlite::try_get::<Attribute>(id, conn)?.is_none() {
                return Err(ApiError::not_found("attribute", id));
            }
            let (key, value) = validate(conn, &input)?;
            let attribute = Attribute {
                id,
                node_id: input.node_id,
                key,
                value,
            };
            derepo::sqlite::save(&attribute, conn)?;
            Ok(attribute)
        })
        .await?;
    Ok(Json(attribute))
}

/// Remove an attribute.
#[utoipa::path(
    delete, path = "/attributes/{id}", tag = "attributes",
    params(("id" = AttributeId, Path)),
    responses((status = 204, description = "Deleted"), (status = 404, body = ErrorBody), (status = 403, body = ErrorBody), (status = 401, body = ErrorBody)),
)]
async fn delete(ctx: Context, Path(id): Path<AttributeId>) -> Result<StatusCode, ApiError> {
    ctx.access.check_write("delete an attribute")?;
    ctx.call(move |conn| -> Result<(), ApiError> {
        let n = conn.execute("DELETE FROM attribute WHERE id = ?1", [id.to_string()])?;
        if n == 0 {
            return Err(ApiError::not_found("attribute", id));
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
