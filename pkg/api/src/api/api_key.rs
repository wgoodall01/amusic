//! API keys. An admin manages all of them, and any user who is logged in manages their own.

use super::user::valid_name;
use super::{PageRef, Paged, permissions};
use crate::auth::Principal;
use crate::db;
use crate::error::{ApiError, ApiResult, Body, ErrorResponse, Params, PathId};
use crate::model::{ApiKey, ApiKeyId, Permission, PrincipalPermission, User, UserId};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use derepo::sqlite::{Connection, Transaction};
use derepo::{Filter, Model, Sql, save, sql};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// An API key, without the key itself.
#[derive(Debug, Serialize, ToSchema)]
pub struct ApiKeyInfo {
    pub id: ApiKeyId,
    pub name: String,
    /// The user it belongs to, or null for a service account.
    #[schema(required)]
    pub owner: Option<UserId>,
    /// How the key starts, to tell which it is.
    #[schema(example = "am_sk_x7Qa")]
    pub hint: String,
    /// What it may do, as long as its owner may too.
    pub permission: Permission,
}

impl ApiKeyInfo {
    fn new(key: ApiKey, permission: Permission) -> Self {
        Self {
            id: key.id,
            name: key.name,
            owner: key.owner,
            hint: key.api_key.chars().take(10).collect(),
            permission,
        }
    }
}

/// Whose keys someone manages. None is everyone's.
#[derive(Clone, Copy, Filter)]
#[derepo(for = "ApiKey")]
struct Scope {
    owner: Option<UserId>,
}

impl Scope {
    fn of(principal: &Principal) -> ApiResult<Self> {
        let owner = if principal.permission.admin {
            None
        } else {
            // Not with a key: it could make another that does more
            Some(principal.require_session()?.0.id)
        };
        Ok(Self { owner })
    }

    fn covers(&self, owner: Option<UserId>) -> bool {
        self.owner.is_none() || self.owner == owner
    }

    /// Someone else's key is not found, the same as one that doesn't exist.
    async fn find(&self, txn: &Transaction, id: ApiKeyId) -> ApiResult<ApiKey> {
        let key = ApiKey::try_get(id, txn).await?;
        key.filter(|key| self.covers(key.owner))
            .ok_or_else(|| ApiError::not_found("No such API key"))
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchApiKeys {
    /// Part of a name. Without it, every key.
    #[serde(default)]
    pub q: String,
}

impl Filter for SearchApiKeys {
    type Model = ApiKey;

    fn to_sql(&self) -> Sql {
        let q = self.q.trim();
        sql!("instr(lower(name), lower({q}))")
    }
}

/// Finds API keys: everyone's for an admin, otherwise your own
#[utoipa::path(
    get,
    path = "/api-keys/search",
    tag = "API key",
    operation_id = "searchApiKeys",
    params(SearchApiKeys, PageRef),
    responses((status = 200, body = Paged<ApiKeyInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn search(
    State(db): State<Connection>,
    principal: Principal,
    Params(search): Params<SearchApiKeys>,
    Params(page): Params<PageRef>,
) -> ApiResult<Json<Paged<ApiKeyInfo>>> {
    let scope = Scope::of(&principal)?;
    let keys = page
        .get(ApiKey::list().filter(scope).filter(search), &db)
        .await?;
    let ids = keys.records.iter().map(|key| key.id.to_string());
    let mut permissions = permissions(ids.collect(), &db).await?;
    // One is missing only if the key was deleted since
    let info = |key: ApiKey| {
        let permission = permissions.remove(&key.id.to_string())?;
        Some(ApiKeyInfo::new(key, permission))
    };
    Ok(Json(Paged {
        records: keys.records.into_iter().filter_map(info).collect(),
        next_cursor: keys.next_cursor,
    }))
}

/// Gets an API key
#[utoipa::path(
    get,
    path = "/api-keys/{id}",
    tag = "API key",
    operation_id = "getApiKey",
    params(("id" = ApiKeyId, Path)),
    responses((status = 200, body = ApiKeyInfo), (status = "default", body = ErrorResponse))
)]
pub async fn get(
    State(db): State<Connection>,
    principal: Principal,
    PathId(id): PathId<ApiKeyId>,
) -> ApiResult<Json<ApiKeyInfo>> {
    let txn = db.begin().await?;
    let key = Scope::of(&principal)?.find(&txn, id).await?;
    let permission = PrincipalPermission::get(id.to_string(), &txn)
        .await?
        .permission;
    Ok(Json(ApiKeyInfo::new(key, permission)))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateApiKey {
    pub name: String,
    /// The user it belongs to. Without one it's a service account, which only an admin can make.
    pub owner: Option<UserId>,
    pub permission: Permission,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedApiKey {
    /// The key itself. This is the only time that the API shows it.
    pub secret: String,
    pub api_key: ApiKeyInfo,
}

/// Creates an API key
#[utoipa::path(
    post,
    path = "/api-keys",
    tag = "API key",
    operation_id = "createApiKey",
    request_body = CreateApiKey,
    responses((status = 200, body = CreatedApiKey), (status = "default", body = ErrorResponse))
)]
pub async fn create(
    State(db): State<Connection>,
    principal: Principal,
    Body(body): Body<CreateApiKey>,
) -> ApiResult<Json<CreatedApiKey>> {
    let scope = Scope::of(&principal)?;
    if !scope.covers(body.owner) {
        return Err(ApiError::forbidden(
            "Only an admin can create an API key that isn't their own",
        ));
    }
    let key = ApiKey {
        id: ApiKeyId::new(),
        api_key: db::new_secret("am_sk_"),
        name: valid_name(&body.name)?,
        owner: body.owner,
    };
    let txn = db.begin().await?;
    if let Some(owner) = key.owner
        && User::try_get(owner, &txn).await?.is_none()
    {
        return Err(ApiError::bad_request("No such owner"));
    }
    save(&key, &txn).await?;
    body.permission.save(&txn, key.id).await?;
    txn.commit().await?;
    Ok(Json(CreatedApiKey {
        secret: key.api_key.clone(),
        api_key: ApiKeyInfo::new(key, body.permission),
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateApiKey {
    pub name: Option<String>,
    pub permission: Option<Permission>,
}

/// Changes an API key. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/api-keys/{id}",
    tag = "API key",
    operation_id = "updateApiKey",
    params(("id" = ApiKeyId, Path)),
    request_body = UpdateApiKey,
    responses((status = 200, body = ApiKeyInfo), (status = "default", body = ErrorResponse))
)]
pub async fn update(
    State(db): State<Connection>,
    principal: Principal,
    PathId(id): PathId<ApiKeyId>,
    Body(body): Body<UpdateApiKey>,
) -> ApiResult<Json<ApiKeyInfo>> {
    let scope = Scope::of(&principal)?;
    let txn = db.begin().await?;
    let mut key = scope.find(&txn, id).await?;
    if let Some(name) = &body.name {
        key.name = valid_name(name)?;
        save(&key, &txn).await?;
    }
    if let Some(permission) = body.permission {
        permission.save(&txn, id).await?;
    }
    let permission = PrincipalPermission::get(id.to_string(), &txn)
        .await?
        .permission;
    txn.commit().await?;
    Ok(Json(ApiKeyInfo::new(key, permission)))
}

/// Deletes an API key, which stops working at once
#[utoipa::path(
    delete,
    path = "/api-keys/{id}",
    tag = "API key",
    operation_id = "deleteApiKey",
    params(("id" = ApiKeyId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn delete(
    State(db): State<Connection>,
    principal: Principal,
    PathId(id): PathId<ApiKeyId>,
) -> ApiResult<StatusCode> {
    let scope = Scope::of(&principal)?;
    let txn = db.begin().await?;
    let key = scope.find(&txn, id).await?;
    derepo::delete(&key, &txn).await?;
    txn.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
