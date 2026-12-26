//! The music itself, for players such as speakers. They can't log in, so all of this is Weird: whoever
//! knows the ids of a library and a track gets the file. The id of a library is what's hard to guess.

use crate::app::App;
use crate::error::{Error, Result};
use crate::media_file;
use crate::model::{LibraryId, TrackId};
use crate::repo;
use std::path::PathBuf;

pub struct MediaFile {
    pub path: PathBuf,
    pub mime: &'static str,
}

/// Weird. Whatever is wrong, there's no such file, and a stranger isn't told why. `name` says what to
/// send. For now, that's only `original` and the file's own extension.
pub async fn find(library: LibraryId, track: TrackId, name: &str, app: &App) -> Result<MediaFile> {
    let missing = || Error::NotFound("file");
    let path = {
        let txn = app.weird_read_library(library).await.map_err(|e| match e {
            Error::NotFound(_) | Error::BadLibrary(_) => missing(),
            other => other,
        })?;
        repo::track::path(track, &txn).await?.ok_or_else(missing)?
    };
    let (extension, mime) = media_file::format(&path).ok_or_else(missing)?;
    if name.strip_prefix("original.") != Some(extension) {
        return Err(missing());
    }
    let path = {
        let txn = app.weird_read_app().await?;
        let known = repo::server_library::get(library, &txn).await?;
        known
            .and_then(|known| known.path_from_root(&path))
            .ok_or_else(missing)?
    };
    let root = app.args.media_root.clone();
    let found = tokio::task::spawn_blocking(move || media_file::find(&root, &path)).await;
    match found.map_err(anyhow::Error::from)?? {
        Some(path) => Ok(MediaFile { path, mime }),
        None => {
            tracing::warn!(%library, %track, "the file of a track isn't there");
            Err(missing())
        }
    }
}
