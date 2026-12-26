//! The permissions of users and API keys. Whoever saves one of those saves this too. Deleting one
//! deletes this, with a trigger.

use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{PermissionSet, PrincipalPermission};
use derepo::sqlite::rusqlite::{self, Row};
use derepo::{Filter, Model, save as save_row};
use std::collections::HashMap;

pub async fn get(principal: impl ToString, txn: &AppReadTxn, _ctx: &Ctx) -> Result<PermissionSet> {
    let row = PrincipalPermission::get(principal.to_string(), txn).await?;
    Ok(row.permission)
}

pub async fn get_many(
    principal: Vec<String>,
    txn: &AppReadTxn,
    _ctx: &Ctx,
) -> Result<HashMap<String, PermissionSet>> {
    #[derive(Filter)]
    #[derepo(for = "PrincipalPermission")]
    struct In {
        #[derepo(op = "in")]
        principal: Vec<String>,
    }
    let count = principal.len().max(1);
    let list = PrincipalPermission::list().filter(In { principal });
    let rows = list.page_size(count).execute(txn).await?.records;
    Ok(rows
        .into_iter()
        .map(|p| (p.principal, p.permission))
        .collect())
}

pub async fn save(
    principal: impl ToString,
    permission: PermissionSet,
    txn: &AppWriteTxn<'_>,
    _ctx: &Ctx,
) -> Result<()> {
    let principal = principal.to_string();
    let row = PrincipalPermission {
        principal,
        permission,
    };
    Ok(save_row(&row, txn).await?)
}

/// Whether there's an admin who can log in. API keys don't count.
pub async fn any_admin_can_log_in(txn: &AppReadTxn, _ctx: &Ctx) -> Result<bool> {
    let any = txn.call(|conn| {
        let sql = "SELECT EXISTS (
                     SELECT 1 FROM permission p
                     JOIN user u ON u.id = p.principal
                     JOIN user_password w ON w.user_id = u.id
                     WHERE p.admin AND u.state = 'active')";
        conn.query_row(sql, [], |row| row.get(0))
    });
    Ok(any.await?)
}

/// From a row of plain SQL, in columns with this prefix.
pub(super) fn from_row(row: &Row, prefix: &str) -> rusqlite::Result<PermissionSet> {
    let get = |name: &str| row.get(format!("{prefix}{name}").as_str());
    Ok(PermissionSet {
        admin: get("admin")?,
        read: get("read")?,
        write: get("write")?,
        play: get("play")?,
    })
}
