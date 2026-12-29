use super::{id, json_ids};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{Playable, RecId, TagUseOn, WorkId};
use derepo::sqlite::rusqlite::{Params, Statement, named_params};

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

/// A track to play.
pub struct Queued {
    pub rec_id: RecId,
    /// The work that it's played for. None if it's for a recording that was asked for itself.
    pub work_id: Option<WorkId>,
}

/// What plays all of something: only tracks that have their file. In no order. A track is there once for
/// each work that it's played for, and once more if its recording was asked for.
///
/// Of each work, it's one performance: all the tracks with the same parent that play some of it. That's
/// the longest, unless `what` says which. One with a track of unknown length counts as the shortest.
pub async fn build_queue(what: &Playable, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<Queued>> {
    let (mut node, mut performance, mut tag, mut with, mut kind) = (None, None, None, None, None);
    match what {
        Playable::Rec { rec_id } => node = Some(rec_id.to_string()),
        Playable::Work { work_id, rec_id } => {
            node = Some(work_id.to_string());
            performance = rec_id.map(|id| id.to_string());
        }
        Playable::Tag { tag_id, attr, on } => {
            tag = Some(tag_id.to_string());
            with = attr.clone();
            kind = on.map(|on| match on {
                TagUseOn::Work => "wrk",
                TagUseOn::Rec => "rec",
            });
        }
    }
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "WITH RECURSIVE
               -- The tag, and those that imply it
               narrower(id) AS (
                 SELECT :tag
                 UNION SELECT i.tag_id FROM narrower n CROSS JOIN tag_implies i ON i.implies_id = n.id),
               -- The works and recs that were asked for
               wanted(id) AS MATERIALIZED (
                 SELECT :node WHERE :node IS NOT NULL
                 UNION SELECT g.node_id FROM narrower n CROSS JOIN tagging g ON g.tag_id = n.id
                  WHERE (:attr IS NULL OR coalesce(g.attr, '') = :attr)
                    AND (:kind IS NULL OR substr(g.node_id, 1, 3) = :kind)),
               -- A work in another that was asked for is played with that one
               above(id, parent_id) AS (
                 SELECT w.id, w.parent_id FROM wanted CROSS JOIN work w ON w.id = wanted.id
                 UNION SELECT a.id, w.parent_id FROM above a CROSS JOIN work w ON w.id = a.parent_id),
               part(work_id, id) AS (
                 SELECT w.id, w.id FROM wanted CROSS JOIN work w ON w.id = wanted.id
                  WHERE w.id NOT IN (SELECT id FROM above WHERE parent_id IN (SELECT id FROM wanted))
                 UNION SELECT p.work_id, w.id FROM part p CROSS JOIN work w ON w.parent_id = p.id),
               track AS (
                 SELECT DISTINCT p.work_id, r.id, coalesce(r.parent_id, r.id) AS performance, a.duration_ms
                   FROM part p CROSS JOIN rec_work rw ON rw.work_id = p.id
                        CROSS JOIN rec r ON r.id = rw.rec_id CROSS JOIN asset a ON a.id = r.asset_id
                  WHERE :performance IS NULL OR coalesce(r.parent_id, r.id) = :performance),
               ranked AS (
                 SELECT work_id, performance, row_number() OVER (
                          PARTITION BY work_id ORDER BY
                            CASE WHEN count(*) = count(duration_ms) THEN sum(duration_ms) END
                              DESC NULLS LAST, performance) AS place
                   FROM track GROUP BY work_id, performance),
               inside(id) AS (
                 SELECT r.id FROM wanted CROSS JOIN rec r ON r.id = wanted.id
                 UNION SELECT r.id FROM inside i CROSS JOIN rec r ON r.parent_id = i.id)
             SELECT t.id AS rec_id, t.work_id FROM ranked JOIN track t USING (work_id, performance)
              WHERE place = 1
             UNION ALL
             SELECT r.id, NULL FROM inside i CROSS JOIN rec r ON r.id = i.id
              WHERE r.asset_id IS NOT NULL",
        )?;
        let params = named_params! {
            ":node": node, ":performance": performance, ":tag": tag, ":attr": with, ":kind": kind,
        };
        let found = query.query_and_then(params, |row| {
            let work: Option<String> = row.get("work_id")?;
            anyhow::Ok(Queued {
                rec_id: id(row, "rec_id")?,
                work_id: work.map(|id| id.parse()).transpose()?,
            })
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
