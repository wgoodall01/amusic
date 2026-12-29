//! Media files. A track, which is a rec with an asset, is what people play. The asset is only its file.

use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::RecId;
use derepo::sqlite::rusqlite::OptionalExtension;

/// Weird: players can't log in. The path of a track's file, from the library's music folder, and the
/// name that ffmpeg has for its codec, if it was ever probed.
pub async fn of_track(id: RecId, txn: &LibReadTxn) -> Result<Option<(String, Option<String>)>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "SELECT a.path, (
               SELECT stream.value->>'codec_name'
               FROM asset_probe p JOIN json_each(p.probe, '$.streams') stream
               WHERE p.asset_id = a.id AND stream.value->>'codec_type' = 'audio'
               LIMIT 1
             ) FROM rec r JOIN asset a ON a.id = r.asset_id WHERE r.id = ?",
        )?;
        query
            .query_row([id.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
    });
    Ok(found.await?)
}

/// Weird: the server does this as it starts. The paths of the first few.
pub async fn first_paths(limit: u32, txn: &LibReadTxn) -> Result<Vec<String>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached("SELECT path FROM asset ORDER BY id LIMIT ?")?;
        let paths = query.query_map([limit], |row| row.get(0))?;
        paths.collect::<derepo::sqlite::rusqlite::Result<_>>()
    });
    Ok(found.await?)
}
