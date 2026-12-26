use super::{id, json_ids};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{CompId, RecId, TrackId};
use derepo::sqlite::rusqlite::{OptionalExtension, Params, Statement};

pub struct TrackRow {
    pub id: TrackId,
    pub rec_id: RecId,
    pub path: String,
    pub title: String,
    pub duration_ms: Option<i64>,
    pub comps: Vec<CompId>,
}

/// Weird: players can't log in. The path of a track's file, from the library's music folder, and the
/// name that ffmpeg has for its codec, if it was ever probed.
pub async fn file(id: TrackId, txn: &LibReadTxn) -> Result<Option<(String, Option<String>)>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT path, (
               SELECT stream.value->>'codec_name'
               FROM track_probe JOIN json_each(probe, '$.streams') stream
               WHERE track_id = track.id AND stream.value->>'codec_type' = 'audio'
               LIMIT 1
             ) FROM track WHERE id = ?",
        )?;
        query
            .query_row([id.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
    });
    Ok(found.await?)
}

/// Weird: the server does this as it starts. The paths of the first few tracks.
pub async fn first_paths(limit: u32, txn: &LibReadTxn) -> Result<Vec<String>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached("SELECT path FROM track ORDER BY id LIMIT ?")?;
        let paths = query.query_map([limit], |row| row.get(0))?;
        paths.collect::<derepo::sqlite::rusqlite::Result<_>>()
    });
    Ok(found.await?)
}

/// These, in no order.
pub async fn some(ids: &[TrackId], txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<TrackRow>> {
    let ids = json_ids(ids);
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT t.id, t.rec_id, t.path, t.title, t.duration_ms,
               (SELECT group_concat(comp_id, ' ' ORDER BY position)
                  FROM track_comp WHERE track_id = t.id) AS comps
             FROM track t WHERE t.id IN (SELECT value FROM json_each(?))",
        )?;
        collect(&mut query, [ids])
    });
    Ok(found.await?)
}

/// In order.
pub async fn of_rec(rec: RecId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<TrackRow>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT t.id, t.rec_id, t.path, t.title, t.duration_ms,
               (SELECT group_concat(comp_id, ' ' ORDER BY position)
                  FROM track_comp WHERE track_id = t.id) AS comps
             FROM track t WHERE t.rec_id = ? ORDER BY t.position",
        )?;
        collect(&mut query, [rec.to_string()])
    });
    Ok(found.await?)
}

/// Those that play this, a part of it, or something that it's part of. By rec, and in order. `comps`
/// has only what's related to this one.
pub async fn playing(comp: CompId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<TrackRow>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(concat!(
            "WITH RECURSIVE ",
            related_comps!(),
            "SELECT t.id, t.rec_id, t.path, t.title, t.duration_ms,
               group_concat(tc.comp_id, ' ' ORDER BY tc.position) AS comps
             FROM related CROSS JOIN track_comp tc ON tc.comp_id = related.id
             JOIN track t ON t.id = tc.track_id
             GROUP BY t.id ORDER BY t.rec_id, t.position",
        ))?;
        collect(&mut query, [comp.to_string()])
    });
    Ok(found.await?)
}

fn collect(query: &mut Statement, params: impl Params) -> anyhow::Result<Vec<TrackRow>> {
    let found = query.query_and_then(params, |row| {
        let comps: Option<String> = row.get("comps")?;
        let comps = comps.iter().flat_map(|ids| ids.split(' '));
        anyhow::Ok(TrackRow {
            id: id(row, "id")?,
            rec_id: id(row, "rec_id")?,
            path: row.get("path")?,
            title: row.get("title")?,
            duration_ms: row.get("duration_ms")?,
            comps: comps.map(|id| id.parse()).collect::<Result<_, _>>()?,
        })
    })?;
    found.collect()
}
