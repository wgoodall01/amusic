//! What the container runs: the API server, and Caddy in front of it.
//!
//! If either one stops, it stops the other and fails, so that Docker can restart the whole
//! container. `container_init healthcheck` asks both whether they work, for Docker's HEALTHCHECK.

use anyhow::{Context, Result, bail};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use std::process::ExitCode;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::timeout;

const COMMANDS: [&[&str]; 2] = [
    // The music is in /data/media, which is where the server looks by itself
    &[
        "/bin/server",
        "--app-dir",
        "/data/app",
        "--public-port",
        "8080",
    ],
    &["/bin/caddy", "run", "--config", "/etc/caddy/Caddyfile"],
];
/// Docker kills everything after 10 seconds.
const GRACE: Duration = Duration::from_secs(8);

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<ExitCode> {
    match std::env::args().nth(1).as_deref() {
        None => run().await,
        Some("healthcheck") => healthcheck().await.map(|()| ExitCode::SUCCESS),
        Some(other) => bail!("unknown command: {other}"),
    }
}

async fn run() -> Result<ExitCode> {
    // Before anything starts: PID 1 ignores a signal that it has no handler for
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;

    let spawn = |command: &[&str]| -> Result<Child> {
        Command::new(command[0])
            .args(&command[1..])
            .spawn()
            .with_context(|| format!("Failed to start {}", command[0]))
    };
    let mut api = spawn(COMMANDS[0])?;
    let mut web = spawn(COMMANDS[1])?;

    let code = tokio::select! {
        _ = terminate.recv() => ExitCode::SUCCESS,
        _ = interrupt.recv() => ExitCode::SUCCESS,
        status = api.wait() => { eprintln!("init: the API server stopped: {}", status?); ExitCode::FAILURE }
        status = web.wait() => { eprintln!("init: Caddy stopped: {}", status?); ExitCode::FAILURE }
    };
    tokio::try_join!(stop(&mut web), stop(&mut api))?;
    Ok(code)
}

async fn stop(child: &mut Child) -> Result<()> {
    // No id: it has stopped already
    if let Some(id) = child.id() {
        kill(Pid::from_raw(id.try_into()?), Signal::SIGTERM)?;
        if timeout(GRACE, child.wait()).await.is_err() {
            child.kill().await?;
        }
    }
    Ok(())
}

/// Through Caddy, so that it covers both.
async fn healthcheck() -> Result<()> {
    let ask = async {
        let mut stream = TcpStream::connect(("127.0.0.1", 8080)).await?;
        let request = b"GET /api/v1/health HTTP/1.0\r\nHost: localhost\r\n\r\n";
        stream.write_all(request).await?;
        let mut response = String::new();
        stream.read_to_string(&mut response).await?;
        anyhow::Ok(response)
    };
    let response = timeout(Duration::from_secs(5), ask).await??;
    let status = response.lines().next().unwrap_or_default();
    if status.split(' ').nth(1) != Some("200") {
        bail!("unhealthy: {response}");
    }
    Ok(())
}
