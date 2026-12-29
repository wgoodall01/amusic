//! What this server knows about each library, in `amusic.db`. For what a library says about itself, see
//! `repo::library`.

use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{LibraryId, ServerLibrary};
use derepo::{Model, save as save_row};

/// Weird: players can't log in. None if we haven't seen its file yet.
pub async fn get(id: LibraryId, txn: &AppReadTxn) -> Result<Option<ServerLibrary>> {
    Ok(ServerLibrary::try_get(id, txn).await?)
}

/// Weird: the server does this as it starts. Adds a library, unless it's here already with a folder.
pub async fn add(library: ServerLibrary, txn: &AppWriteTxn<'_>) -> Result<()> {
    let ServerLibrary {
        id,
        media_root_subpath,
    } = library;
    let sql = "INSERT INTO library (id, media_root_subpath) VALUES (?, ?)
               ON CONFLICT DO UPDATE SET media_root_subpath = excluded.media_root_subpath WHERE media_root_subpath IS NULL";
    txn.call(move |conn| conn.execute(sql, (id.to_string(), media_root_subpath)))
        .await?;
    Ok(())
}

pub async fn save(library: &ServerLibrary, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(library, txn).await?)
}

pub async fn delete(id: LibraryId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let id = id.to_string();
    txn.call(move |conn| conn.execute("DELETE FROM library WHERE id = ?", [id]))
        .await?;
    Ok(())
}
