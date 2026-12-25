use super::id;
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{RecId, Release};

/// What a rec is on.
pub async fn of_rec(rec: RecId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<Release>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT r.* FROM release_rec rr JOIN release r ON r.id = rr.release_id
             WHERE rr.rec_id = ? ORDER BY r.name, r.id",
        )?;
        let found = query.query_and_then([rec.to_string()], |row| {
            anyhow::Ok(Release {
                id: id(row, "id")?,
                name: row.get("name")?,
                notes: row.get("notes")?,
            })
        })?;
        found.collect()
    });
    Ok(found.await?)
}
