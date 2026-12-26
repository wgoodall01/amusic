//! The server itself.

use crate::context::{Ctx, Permission};
use crate::error::Result;
use crate::ffmpeg::{self, FfmpegInfo};
use serde::Serialize;
use std::path::{Path, absolute};
use utoipa::ToSchema;

/// The folders that the server was started with, as whole paths.
#[derive(Debug, Serialize, ToSchema)]
pub struct ServerInfo {
    #[schema(example = "/data/app")]
    pub app_dir: String,
    /// Each library's music is in here, or in a folder inside.
    #[schema(example = "/data/media")]
    pub media_root: String,
}

pub async fn info(ctx: &Ctx) -> Result<ServerInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let args = &ctx.app().args;
    let whole = |folder: &Path| -> Result<String> {
        let folder = absolute(folder).map_err(anyhow::Error::from)?;
        Ok(folder.to_string_lossy().into())
    };
    Ok(ServerInfo {
        app_dir: whole(&args.app_dir)?,
        media_root: whole(&args.media_root)?,
    })
}

pub async fn ffmpeg(ctx: &Ctx) -> Result<FfmpegInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    Ok(ffmpeg::info().await)
}
