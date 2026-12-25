use super::id;
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{CompId, RecId, TrackId};

pub struct TrackRow {
    pub id: TrackId,
    pub title: String,
    pub duration_ms: Option<i64>,
    pub comps: Vec<CompId>,
}

/// In order.
pub async fn of_rec(rec: RecId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<TrackRow>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT t.id, t.title, t.duration_ms,
               (SELECT group_concat(comp_id, ' ' ORDER BY position)
                  FROM track_comp WHERE track_id = t.id) AS comps
             FROM track t WHERE t.rec_id = ? ORDER BY t.position",
        )?;
        let mut rows = query.query([rec.to_string()])?;
        let mut all = Vec::new();
        while let Some(row) = rows.next()? {
            let comps: Option<String> = row.get("comps")?;
            let comps = comps.iter().flat_map(|ids| ids.split(' '));
            all.push(TrackRow {
                id: id(row, "id")?,
                title: row.get("title")?,
                duration_ms: row.get("duration_ms")?,
                comps: comps.map(|id| id.parse()).collect::<Result<_, _>>()?,
            });
        }
        anyhow::Ok(all)
    });
    Ok(found.await?)
}
