use super::error::{ApiError, ApiResult, ErrorResponse};
use crate::app::App;
use crate::error::Error;
use crate::model::{LibraryId, TrackId};
use crate::service::media;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use std::sync::Arc;
use tower_http::services::ServeFile;

/// Gets a track's file
///
/// Players can't log in, so this is for anyone who knows the ids. It takes range requests. The name is
/// `original` and the file's own extension.
#[utoipa::path(
    get,
    path = "/media/{library_id}/{track_id}/{name}",
    tag = "Media",
    operation_id = "getMedia",
    security(()),
    params(
        ("library_id" = LibraryId, Path),
        ("track_id" = TrackId, Path),
        ("name" = String, Path, example = "original.m4a"),
    ),
    responses(
        (status = 200, description = "All of it", content_type = "audio/*", body = Vec<u8>),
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
    let file = media::find(library, track, &name, &app).await?;
    let mime = file.mime.parse().expect("ours are valid");
    let response = ServeFile::new_with_mime(file.path, &mime)
        .try_call(request)
        .await;
    Ok(response.map_err(Error::from)?.map(Body::new))
}
