use crate::app::App;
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
    /// Whether the default folder for music can be read.
    pub media_dir: HealthStatus,
}

/// Whether the server has what it needs to work
#[utoipa::path(
    get,
    path = "/health",
    tag = "System",
    operation_id = "getHealth",
    security(()),
    responses(
        (status = 200, description = "Healthy", body = Health),
        (status = 503, description = "Something is wrong", body = Health),
    )
)]
pub async fn health(State(app): State<Arc<App>>) -> (StatusCode, Json<Health>) {
    let app_dir = &app.args.app_dir;
    let app_dir = check("app_dir", app_dir, writable(app_dir).await);
    let media_dir = match app.default_media_dir().await {
        Ok(folder) => check("media_dir", &folder, readable(&folder).await),
        Err(error) => {
            tracing::error!(%error, "can't tell where the music is");
            HealthStatus::Unhealthy
        }
    };
    let (code, status) = if [app_dir, media_dir] == [HealthStatus::Healthy; 2] {
        (StatusCode::OK, HealthStatus::Healthy)
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, HealthStatus::Unhealthy)
    };
    let health = Health {
        status,
        app_dir,
        media_dir,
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
    operation_id = "getVersion",
    security(()),
    responses((status = 200, description = "The version", body = Version))
)]
pub async fn version() -> Json<Version> {
    Json(Version {
        version: env!("CARGO_PKG_VERSION"),
    })
}
