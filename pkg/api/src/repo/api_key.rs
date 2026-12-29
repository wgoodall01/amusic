use super::{id, permission};
use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{ApiKey, ApiKeyId, PermissionSet};
use crate::page::{PageRef, Paged};
use derepo::{Filter, Model, Sql, save as save_row, sql};

/// Part of a name.
struct Matches(String);

impl Filter for Matches {
    type Model = ApiKey;

    fn to_sql(&self) -> Sql {
        let q = self.0.trim();
        sql!("instr(lower(name), lower({q}))")
    }
}

pub async fn search(
    q: String,
    page: PageRef,
    txn: &AppReadTxn,
    _ctx: &Ctx,
) -> Result<Paged<ApiKey>> {
    page.get(ApiKey::list().filter(Matches(q)), txn).await
}

pub async fn get(id: ApiKeyId, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Option<ApiKey>> {
    Ok(ApiKey::try_get(id, txn).await?)
}

/// Creates or changes one.
pub async fn save(key: &ApiKey, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(key, txn).await?)
}

/// Its permission goes too.
pub async fn delete(key: &ApiKey, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let id = key.id.to_string();
    let sql = "DELETE FROM permission WHERE principal = ?";
    txn.call(move |conn| conn.execute(sql, [id])).await?;
    Ok(derepo::delete(key, txn).await?)
}

/// What an API key and its owner may do, each on their own.
pub struct KnownApiKey {
    pub id: ApiKeyId,
    pub permission: PermissionSet,
    pub owner_permission: Option<PermissionSet>,
}

/// Weird: for authenticating. Not if its owner is disabled.
pub async fn find_by_secret(secret: &str, txn: &AppReadTxn) -> Result<Option<KnownApiKey>> {
    let secret = secret.to_string();
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT k.id, k.owner, p.*,
               o.admin AS owner_admin, o.read AS owner_read,
               o.write AS owner_write, o.play AS owner_play
             FROM api_key k
             JOIN permission p ON p.principal = k.id
             LEFT JOIN permission o ON o.principal = k.owner
             LEFT JOIN user u ON u.id = k.owner
             WHERE k.api_key = ? AND u.state IS NOT 'disabled'",
        )?;
        let mut rows = query.query([secret])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let owned = row.get::<_, Option<String>>("owner")?.is_some();
        anyhow::Ok(Some(KnownApiKey {
            id: id(row, "id")?,
            permission: permission::from_row(row, "")?,
            owner_permission: owned
                .then(|| permission::from_row(row, "owner_"))
                .transpose()?,
        }))
    });
    Ok(found.await?)
}
