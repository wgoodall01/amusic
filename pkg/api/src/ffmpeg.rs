//! The `ffmpeg` and `ffprobe` programs, which whoever installs the server also has to install.

use anyhow::{Context, bail};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use utoipa::ToSchema;

/// The encoders that `transcode.rs` asks for. Some builds of ffmpeg leave out libopus.
const ENCODERS: [&str; 2] = ["flac", "libopus"];

const TIMEOUT: Duration = Duration::from_secs(10);

/// What there is to know about ffmpeg when something doesn't play.
#[derive(Debug, Serialize, ToSchema)]
pub struct FfmpegInfo {
    /// `ffmpeg` and `ffprobe`.
    pub programs: Vec<ProgramInfo>,
    /// What we need to convert music, and this ffmpeg can't write.
    #[schema(example = json!(["libopus"]))]
    pub missing_encoders: Vec<String>,
    /// The kinds of audio that it can read, by its own names.
    #[schema(example = json!(["aac", "alac", "flac"]))]
    pub audio_decoders: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProgramInfo {
    #[schema(example = "ffmpeg")]
    pub name: String,
    /// Null if it isn't installed.
    #[schema(required, example = "/usr/bin/ffmpeg")]
    pub path: Option<String>,
    #[schema(required, example = "8.0.1")]
    pub version: Option<String>,
    /// All that it says about its version: how it was built, and its libraries.
    #[schema(required)]
    pub details: Option<String>,
    /// Why it doesn't run.
    #[schema(required)]
    pub error: Option<String>,
}

pub async fn info() -> FfmpegInfo {
    let (ffmpeg, ffprobe, encoders, decoders) = tokio::join!(
        program("ffmpeg"),
        program("ffprobe"),
        output("ffmpeg", "-encoders"),
        output("ffmpeg", "-decoders"),
    );
    let encoders = audio(&encoders.unwrap_or_default());
    let missing = ENCODERS.map(String::from).into_iter();
    FfmpegInfo {
        // If it doesn't run at all, that's the problem
        missing_encoders: if ffmpeg.error.is_none() {
            missing.filter(|name| !encoders.contains(name)).collect()
        } else {
            Vec::new()
        },
        audio_decoders: audio(&decoders.unwrap_or_default()),
        programs: vec![ffmpeg, ffprobe],
    }
}

async fn program(name: &str) -> ProgramInfo {
    let path = find(name);
    let said = match path {
        Some(_) => output(name, "-version").await,
        None => Err(anyhow::anyhow!("It isn't installed")),
    };
    let (details, error) = match said {
        Ok(details) => (Some(details), None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };
    ProgramInfo {
        name: name.into(),
        path: path.map(|path| path.to_string_lossy().into()),
        version: details.as_deref().and_then(version).map(Into::into),
        details,
        error,
    }
}

/// Where the system finds a program.
fn find(name: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

async fn output(name: &str, arg: &str) -> anyhow::Result<String> {
    let running = Command::new(name)
        .args(["-hide_banner", arg])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(TIMEOUT, running)
        .await
        .context("It doesn't answer")?
        .context("It doesn't start")?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{}: {}", output.status, error.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

/// From `ffmpeg version 8.0.1 Copyright (c)...`
fn version(details: &str) -> Option<&str> {
    let (_, rest) = details.split_once(" version ")?;
    rest.split_whitespace().next()
}

/// The names in a list of encoders or decoders, of those for audio. A line is like
/// ` A....D flac    FLAC (Free Lossless Audio Codec)`, below a legend that ends with dashes.
fn audio(list: &str) -> Vec<String> {
    let lines = list
        .lines()
        .skip_while(|line| !line.trim().starts_with("---"));
    lines
        .skip(1)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            words.next()?.starts_with('A').then(|| words.next())?
        })
        .map(Into::into)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_what_ffmpeg_says() {
        let said =
            "ffmpeg version n8.0.1-3 Copyright (c) 2000-2025 the FFmpeg developers\nbuilt with gcc";
        assert_eq!(version(said), Some("n8.0.1-3"));
        let list = "Encoders:\n V..... = Video\n A..... = Audio\n ------\n V....D png   PNG image\n \
                    A....D flac  FLAC (Free Lossless Audio Codec)\n A....D libopus  Opus (codec opus)";
        assert_eq!(audio(list), ["flac", "libopus"]);
    }

    #[tokio::test]
    async fn the_one_here_has_all_we_need() {
        let info = info().await;
        for program in &info.programs {
            assert!(program.version.is_some(), "{program:?}");
        }
        assert!(info.missing_encoders.is_empty(), "{info:?}");
        assert!(info.audio_decoders.contains(&"aac".into()), "{info:?}");

        let none = program("no_such_program").await;
        assert!(none.path.is_none() && none.error.is_some());
    }
}
