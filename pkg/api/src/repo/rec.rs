use super::{id, json_ids};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{RecId, WorkId};
use derepo::sqlite::rusqlite::{Params, Statement};

/// A rec, with what its file says if it's a track.
pub struct RecRow {
    pub id: RecId,
    pub parent_id: Option<RecId>,
    pub position: Option<i64>,
    pub name: Option<String>,
    pub notes: Option<String>,
    pub file: Option<FileRow>,
    /// What it plays itself, in order. Only a track does.
    pub works: Vec<WorkId>,
}

pub struct FileRow {
    pub path: String,
    pub title: String,
    pub duration_ms: Option<i64>,
}

fn select(with: &str, from: &str) -> String {
    format!(
        "{with} SELECT r.*, a.path, a.title, a.duration_ms,
           (SELECT group_concat(work_id, ' ' ORDER BY position)
              FROM rec_work WHERE rec_id = r.id) AS works
         FROM {from} LEFT JOIN asset a ON a.id = r.asset_id"
    )
}

/// The given ones, and all that they're part of.
const UP: &str = "WITH RECURSIVE up(id) AS (
    SELECT value FROM json_each(?)
    UNION SELECT r.parent_id FROM up JOIN rec r ON r.id = up.id WHERE r.parent_id IS NOT NULL)";

/// Every one, in no order.
pub async fn all(txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<RecRow>> {
    let all = txn.call(|conn| {
        let mut query = conn.prepare_cached(&select("", "rec r"))?;
        collect(&mut query, [])
    });
    Ok(all.await?)
}

/// These, and everything they're part of. In no order.
pub async fn with_ancestors(ids: &[RecId], txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<RecRow>> {
    let ids = json_ids(ids);
    let found = txn.call(move |conn| {
        let sql = select(UP, "up CROSS JOIN rec r ON r.id = up.id");
        let mut query = conn.prepare_cached(&sql)?;
        collect(&mut query, [ids])
    });
    Ok(found.await?)
}

/// Everything in the whole recs that these are, or are part of. In no order.
pub async fn whole(ids: &[RecId], txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<RecRow>> {
    let ids = json_ids(ids);
    let found = txn.call(move |conn| {
        let with = format!(
            "{UP}, down(id) AS (
               SELECT r.id FROM up CROSS JOIN rec r ON r.id = up.id WHERE r.parent_id IS NULL
               UNION SELECT r.id FROM down CROSS JOIN rec r ON r.parent_id = down.id)"
        );
        let sql = select(&with, "down CROSS JOIN rec r ON r.id = down.id");
        let mut query = conn.prepare_cached(&sql)?;
        collect(&mut query, [ids])
    });
    Ok(found.await?)
}

/// The tracks that play this or a part of it, each with which of those it plays, in order.
pub async fn playing(
    work: WorkId,
    txn: &LibReadTxn,
    _ctx: &Ctx,
) -> Result<Vec<(RecId, Vec<WorkId>)>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "WITH RECURSIVE down(id) AS (
               SELECT ? UNION SELECT w.id FROM down JOIN work w ON w.parent_id = down.id)
             SELECT p.rec_id, group_concat(p.work_id, ' ' ORDER BY p.position) AS works
             FROM down CROSS JOIN rec_work p ON p.work_id = down.id GROUP BY p.rec_id",
        )?;
        let found = query.query_and_then([work.to_string()], |row| {
            anyhow::Ok((id(row, "rec_id")?, work_ids(row.get("works")?)?))
        })?;
        found.collect()
    });
    Ok(found.await?)
}

fn collect(query: &mut Statement, params: impl Params) -> anyhow::Result<Vec<RecRow>> {
    let found = query.query_and_then(params, |row| {
        let parent: Option<String> = row.get("parent_id")?;
        let path: Option<String> = row.get("path")?;
        let file = |path| {
            anyhow::Ok(FileRow {
                path,
                title: row.get("title")?,
                duration_ms: row.get("duration_ms")?,
            })
        };
        anyhow::Ok(RecRow {
            id: id(row, "id")?,
            parent_id: parent.map(|id| id.parse()).transpose()?,
            position: row.get("position")?,
            name: row.get("name")?,
            notes: row.get("notes")?,
            file: path.map(file).transpose()?,
            works: work_ids(row.get("works")?)?,
        })
    })?;
    found.collect()
}

fn work_ids(joined: Option<String>) -> anyhow::Result<Vec<WorkId>> {
    let ids = joined.iter().flat_map(|ids| ids.split(' '));
    Ok(ids.map(|id| id.parse()).collect::<Result<_, _>>()?)
}
