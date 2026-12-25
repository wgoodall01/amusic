//! API keys. An admin manages all of them, and any user who is logged in manages their own.

use super::{new_secret, valid_name};
use crate::app::App;
use crate::context::{Caller, Ctx, Permission, Principal};
use crate::db::AppReadTxn;
use crate::error::{Error, Result};
use crate::model::{ApiKey, ApiKeyId, PermissionSet, UserId};
use crate::page::{PageRef, Paged};
use crate::repo;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const PREFIX: &str = "am_sk_";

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
    pub permission: PermissionSet,
}

impl ApiKeyInfo {
    fn new(key: ApiKey, permission: PermissionSet) -> Self {
        Self {
            id: key.id,
            name: key.name,
            owner: key.owner,
            hint: key.api_key.chars().take(10).collect(),
            permission,
        }
    }
}

/// API keys with this in their name: everyone's for an admin, otherwise the caller's own.
pub async fn search(q: String, page: PageRef, ctx: &Ctx) -> Result<Paged<ApiKeyInfo>> {
    let owner = manages(ctx).await?;
    let txn = ctx.read_app().await?;
    let keys = repo::api_key::search(owner, q, page, &txn, ctx).await?;
    let ids = keys.records.iter().map(|key| key.id.to_string());
    let permissions = repo::permission::get_many(ids.collect(), &txn, ctx).await?;
    let info = |key: ApiKey| {
        let permission = permissions[&key.id.to_string()];
        ApiKeyInfo::new(key, permission)
    };
    Ok(Paged {
        records: keys.records.into_iter().map(info).collect(),
        next_cursor: keys.next_cursor,
    })
}

pub async fn get(id: ApiKeyId, ctx: &Ctx) -> Result<ApiKeyInfo> {
    let txn = ctx.read_app().await?;
    let key = find(id, &txn, ctx).await?;
    let permission = repo::permission::get(id, &txn, ctx).await?;
    Ok(ApiKeyInfo::new(key, permission))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateApiKey {
    pub name: String,
    /// The user it belongs to. Without one it's a service account, which only an admin can make.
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
    let manages = manages(ctx).await?;
    if manages.is_some() && manages != input.owner {
        return Err(Error::NotYourApiKey);
    }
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
    repo::permission::save(key.id, input.permission, &txn, ctx).await?;
    txn.commit().await?;
    Ok(CreatedApiKey {
        secret: key.api_key.clone(),
        api_key: ApiKeyInfo::new(key, input.permission),
    })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateApiKey {
    pub name: Option<String>,
    pub permission: Option<PermissionSet>,
}

pub async fn update(id: ApiKeyId, input: UpdateApiKey, ctx: &mut Ctx) -> Result<ApiKeyInfo> {
    let (txn, ctx) = ctx.write_app().await?;
    let mut key = find(id, &txn, ctx).await?;
    if let Some(name) = &input.name {
        key.name = valid_name(name)?;
        repo::api_key::save(&key, &txn, ctx).await?;
    }
    if let Some(permission) = input.permission {
        repo::permission::save(id, permission, &txn, ctx).await?;
    }
    let permission = repo::permission::get(id, &txn, ctx).await?;
    txn.commit().await?;
    Ok(ApiKeyInfo::new(key, permission))
}

/// Deletes an API key, which stops working at once.
pub async fn delete(id: ApiKeyId, ctx: &mut Ctx) -> Result<()> {
    let (txn, ctx) = ctx.write_app().await?;
    let key = find(id, &txn, ctx).await?;
    repo::api_key::delete(&key, &txn, ctx).await?;
    txn.commit().await?;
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

/// Whose API keys the caller manages. None is everyone's.
async fn manages(ctx: &Ctx) -> Result<Option<UserId>> {
    if ctx.has_permission(&[Permission::Admin]).await {
        Ok(None)
    } else {
        // Not with a key: it could make another that does more
        Ok(Some(ctx.require_user()?))
    }
}

/// Someone else's key is not found, the same as one that doesn't exist.
async fn find(id: ApiKeyId, txn: &AppReadTxn, ctx: &Ctx) -> Result<ApiKey> {
    let manages = manages(ctx).await?;
    let key = repo::api_key::get(id, txn, ctx).await?;
    key.filter(|key| manages.is_none() || manages == key.owner)
        .ok_or(Error::NotFound("API key"))
}
