use super::error::{ApiResult, ErrorResponse};
use crate::app::App;
use crate::context::Ctx;
use crate::ffmpeg::FfmpegInfo;
use crate::service::system::{self, ServerInfo};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Unhealthy,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Health {
    /// Healthy if everything below is.
    pub status: HealthStatus,
    /// Whether the folder for the library can be written to.
    pub app_dir: HealthStatus,
    /// Whether the folder for music can be read.
    pub media_root: HealthStatus,
}

/// Whether the server has what it needs to work
#[utoipa::path(
    get,
    path = "/health",
    tag = "System",
    operation_id = "health_get",
    security(()),
    responses(
        (status = 200, description = "Healthy", body = Health),
        (status = 503, description = "Something is wrong", body = Health),
    )
)]
pub async fn health(State(app): State<Arc<App>>) -> (StatusCode, Json<Health>) {
    let app_dir = &app.args.app_dir;
    let app_dir = check("app_dir", app_dir, writable(app_dir).await);
    let media_root = &app.args.media_root;
    let media_root = check("media_root", media_root, readable(media_root).await);
    let (code, status) = if [app_dir, media_root] == [HealthStatus::Healthy; 2] {
        (StatusCode::OK, HealthStatus::Healthy)
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, HealthStatus::Unhealthy)
    };
    let health = Health {
        status,
        app_dir,
        media_root,
    };
    (code, Json(health))
}

fn check(name: &str, path: &Path, result: std::io::Result<()>) -> HealthStatus {
    match result {
        Ok(()) => HealthStatus::Healthy,
        Err(error) => {
            tracing::error!(name, path = %path.display(), %error, "unhealthy");
            HealthStatus::Unhealthy
        }
    }
}

async fn readable(dir: &Path) -> std::io::Result<()> {
    tokio::fs::read_dir(dir).await?.next_entry().await?;
    Ok(())
}

/// Permission bits don't tell: only writing does, on a read-only mount or as another user.
async fn writable(dir: &Path) -> std::io::Result<()> {
    let file = dir.join(".amusic-health");
    tokio::fs::write(&file, b"").await?;
    match tokio::fs::remove_file(&file).await {
        // Another check, at the same time, got to it first
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Version {
    #[schema(example = "0.1.0")]
    pub version: &'static str,
}

/// Which version of amusic this is
#[utoipa::path(
    get,
    path = "/version",
    tag = "System",
    operation_id = "version_get",
    security(()),
    responses((status = 200, description = "The version", body = Version))
)]
pub async fn version() -> Json<Version> {
    Json(Version {
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Which folders the server uses
#[utoipa::path(
    get,
    path = "/server",
    tag = "System",
    operation_id = "admin_server_get",
    responses((status = 200, body = ServerInfo), (status = "default", body = ErrorResponse))
)]
pub async fn server(ctx: Ctx) -> ApiResult<Json<ServerInfo>> {
    Ok(Json(system::info(&ctx).await?))
}

/// Which ffmpeg the server converts music with, and what it can do
#[utoipa::path(
    get,
    path = "/ffmpeg",
    tag = "System",
    operation_id = "admin_ffmpeg_get",
    responses((status = 200, body = FfmpegInfo), (status = "default", body = ErrorResponse))
)]
pub async fn ffmpeg(ctx: Ctx) -> ApiResult<Json<FfmpegInfo>> {
    Ok(Json(system::ffmpeg(&ctx).await?))
}
