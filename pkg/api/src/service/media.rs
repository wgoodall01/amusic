//! The music itself, for players such as speakers. They can't log in, so all of this is Weird: whoever
//! knows the ids of a library and a track gets the file. The id of a library is what's hard to guess.

use crate::app::App;
use crate::config::TranscodeCacheSize;
use crate::error::{Error, Result};
use crate::log::note;
use crate::media_file;
use crate::model::{LibraryId, RecId};
use crate::repo;
use crate::transcode::{Format, Source, Transcoded};
use std::path::PathBuf;
use std::time::Instant;

/// Those that ffmpeg knows by these names have lost something already. Any other may not have.
const LOSSY: [&str; 7] = ["aac", "ac3", "mp3", "opus", "vorbis", "wmav2", "wmapro"];

pub enum Media {
    Original {
        path: PathBuf,
        mime: &'static str,
    },
    Transcoded {
        file: Transcoded,
        mime: &'static str,
    },
}

/// Weird. Whatever is wrong, there's no such file, and a stranger isn't told why. `name` says what to
/// send: `original`, with any extension or none, or `transcode.flac` or `transcode.ogg`. `growing` says
/// that the caller can take a transcoded file while it's being made.
pub async fn find(
    library: LibraryId,
    track: RecId,
    name: &str,
    growing: bool,
    app: &App,
) -> Result<Media> {
    let missing = || Error::NotFound("file");
    note("track_id", tracing::field::display(track));
    let format = match name.split_once('.') {
        None if name == "original" => None,
        Some(("original", _)) => None,
        Some(("transcode", "flac")) => Some(Format::Flac),
        Some(("transcode", "ogg")) => Some(Format::Opus),
        _ => return Err(missing()),
    };
    note("format", format.map_or("original", Format::name));
    let (path, codec) = {
        let txn = app.weird_read_library(library).await.map_err(|e| match e {
            Error::NotFound(_) | Error::BadLibrary(_) => missing(),
            other => other,
        })?;
        repo::asset::of_track(track, &txn)
            .await?
            .ok_or_else(missing)?
    };
    let (_, mime) = media_file::format(&path).ok_or_else(missing)?;
    let (path, cache_size) = {
        let txn = app.weird_read_app().await?;
        let known = repo::server_library::get(library, &txn).await?;
        let path = known.and_then(|known| known.path_from_root(&path));
        let TranscodeCacheSize(size) = app.setting(&txn).await?;
        (path.ok_or_else(missing)?, size)
    };
    let root = app.args.media_root.clone();
    let began = Instant::now();
    let found = tokio::task::spawn_blocking(move || media_file::find(&root, &path)).await;
    let Some(path) = found.map_err(anyhow::Error::from)?? else {
        tracing::warn!(%library, %track, "the file of a track isn't there");
        return Err(missing());
    };
    // The disk may be asleep, or at the other end of a network
    let took_ms = began.elapsed().as_millis() as u64;
    tracing::debug!(path = %path.display(), took_ms, "found the file");
    let Some(format) = format else {
        return Ok(Media::Original { path, mime });
    };
    let source = Source {
        id: format!("{library}/{track}"),
        path,
        lossy: codec.is_some_and(|codec| LOSSY.contains(&codec.as_str())),
    };
    let file = app.transcoder.get(source, format, growing, cache_size);
    Ok(Media::Transcoded {
        file: file.await?,
        mime: format.mime(),
    })
}
