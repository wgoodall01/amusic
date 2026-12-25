use super::{id, json_ids};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{RecId, Release, ReleaseId};
use derepo::Model;
use derepo::sqlite::rusqlite::{Params, Statement};

pub async fn get(id: ReleaseId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Option<Release>> {
    Ok(Release::try_get(id, txn).await?)
}

/// These, or without `only`, every one. In no order.
pub async fn list(
    only: Option<&[ReleaseId]>,
    txn: &LibReadTxn,
    _ctx: &Ctx,
) -> Result<Vec<Release>> {
    let only = only.map(json_ids);
    let all = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT * FROM release WHERE ?1 IS NULL OR id IN (SELECT value FROM json_each(?1))",
        )?;
        collect(&mut query, [only])
    });
    Ok(all.await?)
}

/// What a rec is on.
pub async fn of_rec(rec: RecId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<Release>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT r.* FROM release_rec rr JOIN release r ON r.id = rr.release_id
             WHERE rr.rec_id = ? ORDER BY r.name, r.id",
        )?;
        collect(&mut query, [rec.to_string()])
    });
    Ok(found.await?)
}

/// What's on it, in order.
pub async fn recs(release: ReleaseId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<RecId>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT rec_id FROM release_rec WHERE release_id = ? ORDER BY position",
        )?;
        query
            .query_and_then([release.to_string()], |row| id(row, "rec_id"))?
            .collect()
    });
    Ok(found.await?)
}

fn collect(query: &mut Statement, params: impl Params) -> anyhow::Result<Vec<Release>> {
    let found = query.query_and_then(params, |row| {
        anyhow::Ok(Release {
            id: id(row, "id")?,
            name: row.get("name")?,
            notes: row.get("notes")?,
        })
    })?;
    found.collect()
}
