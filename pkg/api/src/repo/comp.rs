use super::{id, json_ids};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{Comp, CompId};
use derepo::sqlite::rusqlite::{Params, Statement};

/// Every one, in no order.
pub async fn all(txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<Comp>> {
    let all = txn.call(|conn| {
        let mut query = conn.prepare_cached("SELECT * FROM comp")?;
        collect(&mut query, [])
    });
    Ok(all.await?)
}

/// These, and everything they're part of. In no order.
pub async fn with_ancestors(ids: &[CompId], txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<Comp>> {
    let ids = json_ids(ids);
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "WITH RECURSIVE up(id) AS (
               SELECT value FROM json_each(?)
               UNION SELECT c.parent_id FROM up JOIN comp c ON c.id = up.id
                WHERE c.parent_id IS NOT NULL)
             SELECT c.* FROM up CROSS JOIN comp c ON c.id = up.id",
        )?;
        collect(&mut query, [ids])
    });
    Ok(found.await?)
}

/// This one and all its parts, at any depth. In no order.
pub async fn with_parts(id: CompId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<CompId>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "WITH RECURSIVE down(id) AS (
               SELECT ? UNION SELECT c.id FROM down JOIN comp c ON c.parent_id = down.id)
             SELECT id FROM down",
        )?;
        query
            .query_and_then([id.to_string()], |row| super::id(row, "id"))?
            .collect()
    });
    Ok(found.await?)
}

fn collect(query: &mut Statement, params: impl Params) -> anyhow::Result<Vec<Comp>> {
    let found = query.query_and_then(params, |row| {
        let parent: Option<String> = row.get("parent_id")?;
        anyhow::Ok(Comp {
            id: id(row, "id")?,
            parent_id: parent.map(|id| id.parse()).transpose()?,
            position: row.get("position")?,
            name: row.get("name")?,
            notes: row.get("notes")?,
        })
    })?;
    found.collect()
}
