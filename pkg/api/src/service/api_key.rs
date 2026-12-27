//! API keys, which only admins manage. One belongs to a user, or is a service account.

use super::{new_secret, valid_name};
use crate::app::App;
use crate::context::{Caller, Ctx, Permission, Principal};
use crate::db::AppReadTxn;
use crate::error::{Error, Result};
use crate::model::{ApiKey, ApiKeyId, PermissionSet, User, UserId};
use crate::page::{PageRef, Paged};
use crate::repo;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

pub const PREFIX: &str = "am_sk_";

/// An API key, without the key itself.
#[derive(Debug, Serialize, ToSchema)]
pub struct ApiKeyInfo {
    pub id: ApiKeyId,
    pub name: String,
    /// The user it belongs to, or null for a service account.
    #[schema(required)]
    pub owner: Option<ApiKeyOwner>,
    /// How the key starts, to tell which it is.
    #[schema(example = "am_sk_x7Qa")]
    pub hint: String,
    /// What it may do, as long as its owner may too.
    pub permission: PermissionSet,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApiKeyOwner {
    pub id: UserId,
    pub name: String,
}

impl ApiKeyInfo {
    fn new(key: ApiKey, owner: Option<User>, permission: PermissionSet) -> Self {
        Self {
            id: key.id,
            name: key.name,
            owner: owner.map(|user| ApiKeyOwner {
                id: user.id,
                name: user.name,
            }),
            hint: key.api_key.chars().take(10).collect(),
            permission,
        }
    }
}

/// API keys with this in their name.
pub async fn search(q: String, page: PageRef, ctx: &Ctx) -> Result<Paged<ApiKeyInfo>> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let txn = ctx.read_app().await?;
    let keys = repo::api_key::search(q, page, &txn, ctx).await?;
    let ids = keys.records.iter().map(|key| key.id.to_string());
    let permissions = repo::permission::get_many(ids.collect(), &txn, ctx).await?;
    let owners = keys.records.iter().filter_map(|key| key.owner).collect();
    let owners = repo::user::get_many(owners, &txn, ctx).await?;
    let owners: HashMap<_, _> = owners.into_iter().map(|u| (u.id.to_string(), u)).collect();
    let info = |key: ApiKey| {
        let permission = permissions[&key.id.to_string()];
        let owner = key
            .owner
            .and_then(|id| owners.get(&id.to_string()).cloned());
        ApiKeyInfo::new(key, owner, permission)
    };
    Ok(Paged {
        records: keys.records.into_iter().map(info).collect(),
        next_cursor: keys.next_cursor,
    })
}

pub async fn get(id: ApiKeyId, ctx: &Ctx) -> Result<ApiKeyInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let txn = ctx.read_app().await?;
    info(find(id, &txn, ctx).await?, &txn, ctx).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateApiKey {
    pub name: String,
    /// The user it belongs to. Without one it's a service account.
    pub owner: Option<UserId>,
    pub permission: PermissionSet,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedApiKey {
    /// The key itself. This is the only time that the API shows it.
    pub secret: String,
    pub api_key: ApiKeyInfo,
}

pub async fn create(input: CreateApiKey, ctx: &mut Ctx) -> Result<CreatedApiKey> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let key = ApiKey {
        id: ApiKeyId::new(),
        api_key: new_secret(PREFIX),
        name: valid_name(&input.name)?,
        owner: input.owner,
    };

    let (txn, ctx) = ctx.write_app().await?;
    if let Some(owner) = key.owner
        && repo::user::get(owner, &txn, ctx).await?.is_none()
    {
        return Err(Error::Invalid("No such owner"));
    }
    repo::api_key::save(&key, &txn, ctx).await?;
    repo::permission::save(key.id, input.permission.implied(), &txn, ctx).await?;
    let secret = key.api_key.clone();
    let api_key = info(key, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(id = %api_key.id, "created an API key");
    Ok(CreatedApiKey { secret, api_key })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateApiKey {
    pub name: Option<String>,
    pub permission: Option<PermissionSet>,
}

pub async fn update(id: ApiKeyId, input: UpdateApiKey, ctx: &mut Ctx) -> Result<ApiKeyInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let mut key = find(id, &txn, ctx).await?;
    if let Some(name) = &input.name {
        key.name = valid_name(name)?;
        repo::api_key::save(&key, &txn, ctx).await?;
    }
    if let Some(permission) = input.permission {
        repo::permission::save(id, permission.implied(), &txn, ctx).await?;
    }
    let info = info(key, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(%id, "changed an API key");
    Ok(info)
}

/// Deletes an API key, which stops working at once.
pub async fn delete(id: ApiKeyId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    let key = find(id, &txn, ctx).await?;
    repo::api_key::delete(&key, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(%id, "deleted an API key");
    Ok(())
}

/// Weird: `Ctx::from_request` calls this to find out who is asking.
pub async fn authenticate(secret: &str, app: &App) -> Result<Caller> {
    let txn = app.weird_read_app().await?;
    let known = repo::api_key::find_by_secret(secret, &txn).await?;
    let key = known.ok_or(Error::WrongToken)?;
    let owner = key.owner_permission.unwrap_or(PermissionSet::ADMIN);
    Ok(Caller {
        principal: Principal::ApiKey(key.id),
        session_id: None,
        permission: key.permission.and(owner),
    })
}

async fn find(id: ApiKeyId, txn: &AppReadTxn, ctx: &Ctx) -> Result<ApiKey> {
    let key = repo::api_key::get(id, txn, ctx).await?;
    key.ok_or(Error::NotFound("API key"))
}

async fn info(key: ApiKey, txn: &AppReadTxn, ctx: &Ctx) -> Result<ApiKeyInfo> {
    let owner = match key.owner {
        Some(owner) => repo::user::get(owner, txn, ctx).await?,
        None => None,
    };
    let permission = repo::permission::get(key.id, txn, ctx).await?;
    Ok(ApiKeyInfo::new(key, owner, permission))
}
