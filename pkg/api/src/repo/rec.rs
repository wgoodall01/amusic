use super::{id, json_ids};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{CompId, Rec, RecId};
use derepo::Model;

pub async fn get(id: RecId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Option<Rec>> {
    Ok(Rec::try_get(id, txn).await?)
}

/// A rec, with what its tracks say about it.
pub struct RecRow {
    pub id: RecId,
    pub name: String,
    pub duration_ms: Option<i64>,
    /// What it plays, in order.
    pub comps: Vec<CompId>,
}

/// These, or without `only`, every one. In no order.
pub async fn list(only: Option<&[RecId]>, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<RecRow>> {
    let only = only.map(json_ids);
    let all = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT r.id, r.name,
               (SELECT sum(duration_ms) FROM track WHERE rec_id = r.id) AS duration_ms,
               (SELECT group_concat(tc.comp_id, ' ' ORDER BY t.position, tc.position)
                  FROM track t JOIN track_comp tc ON tc.track_id = t.id
                 WHERE t.rec_id = r.id) AS comps
             FROM rec r WHERE ?1 IS NULL OR r.id IN (SELECT value FROM json_each(?1))",
        )?;
        let mut rows = query.query([only])?;
        let mut all = Vec::new();
        while let Some(row) = rows.next()? {
            let comps: Option<String> = row.get("comps")?;
            let comps = comps.iter().flat_map(|ids| ids.split(' '));
            all.push(RecRow {
                id: id(row, "id")?,
                name: row.get("name")?,
                duration_ms: row.get("duration_ms")?,
                comps: comps.map(|id| id.parse()).collect::<Result<_, _>>()?,
            });
        }
        anyhow::Ok(all)
    });
    Ok(all.await?)
}

/// Those with a track that plays this, a part of it, or something that it's part of.
pub async fn playing(comp: CompId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<RecId>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "WITH RECURSIVE
               up(id) AS (SELECT ?1 UNION SELECT c.parent_id FROM up JOIN comp c ON c.id = up.id
                           WHERE c.parent_id IS NOT NULL),
               down(id) AS (SELECT ?1 UNION SELECT c.id FROM down JOIN comp c ON c.parent_id = down.id)
             SELECT DISTINCT t.rec_id AS id FROM (SELECT id FROM up UNION SELECT id FROM down) c
             CROSS JOIN track_comp tc ON tc.comp_id = c.id
             JOIN track t ON t.id = tc.track_id",
        )?;
        query
            .query_and_then([comp.to_string()], |row| id(row, "id"))?
            .collect()
    });
    Ok(found.await?)
}
