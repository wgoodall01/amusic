use super::error::{ApiError, ApiResult, ErrorResponse};
use crate::app::App;
use crate::error::Error;
use crate::model::{LibraryId, RecId};
use crate::service::media::{self, Media};
use crate::transcode::{self, Transcoded};
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::sync::Arc;
use tower_http::services::ServeFile;

/// Gets a track's file
///
/// A track is a recording with a file. Players can't log in, so this is for anyone who knows the ids. It takes range requests. The name is
/// one of:
///
/// - `original`, for the file as it is. It can end in any extension, for players that go by that.
/// - `transcode.flac`, which loses nothing.
/// - `transcode.ogg`, for Opus at 128 kbit/s.
///
/// The first request for a transcoded file can get all of it as it's made, without its length. A
/// request for only a part waits until it's whole.
#[utoipa::path(
    get,
    path = "/media/{library_id}/{track_id}/{name}",
    tag = "Media",
    operation_id = "media_get",
    security(()),
    params(
        ("library_id" = LibraryId, Path),
        ("track_id" = RecId, Path),
        ("name" = String, Path, example = "original.m4a"),
    ),
    responses(
        (status = 200, description = "All of it. It has no length if it's still being made", content_type = "audio/*", body = Vec<u8>),
        (status = 206, description = "The range asked for", content_type = "audio/*", body = Vec<u8>),
        (status = "default", body = ErrorResponse),
    )
)]
pub async fn get(
    State(app): State<Arc<App>>,
    path: Result<Path<(String, String, String)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> ApiResult<Response> {
    let ids = path.ok().and_then(|Path((library, track, name))| {
        Some((library.parse().ok()?, track.parse().ok()?, name))
    });
    let (library, track, name) =
        ids.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No such file"))?;
    let range = request.headers().get(header::RANGE);
    let growing = range.is_none_or(|range| range == "bytes=0-");
    // The lease is for as long as it takes to open the file
    let (path, mime, _lease) = match media::find(library, track, &name, growing, &app).await? {
        Media::Original { path, mime } => (path, mime, None),
        Media::Transcoded { file, mime } => match file {
            Transcoded::Whole(path, lease) => (path, mime, Some(lease)),
            Transcoded::Growing(file, progress) => {
                let headers = [
                    (header::CONTENT_TYPE, mime),
                    (header::ACCEPT_RANGES, "bytes"),
                ];
                let body = Body::from_stream(transcode::follow(file, progress));
                return Ok((headers, body).into_response());
            }
        },
    };
    let mime = mime.parse().expect("ours are valid");
    let response = ServeFile::new_with_mime(path, &mime)
        .try_call(request)
        .await;
    Ok(response.map_err(Error::from)?.map(Body::new))
}
