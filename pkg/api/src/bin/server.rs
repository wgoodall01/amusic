use anyhow::{Context, Result};
use api::api::auth::needs_first_time_setup;
use api::config::Config;
use api::http_server::{self, AppState};
use std::io::IsTerminal;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let config = Config::try_from_env()?;
    let mut terminate = signal(SignalKind::terminate())?;
    let state = AppState::new(config.clone()).await?;
    if needs_first_time_setup(&state.db).await? {
        tracing::warn!("There are no users yet. The first person to open the app creates one");
    }
    let listener = TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("Failed to listen on {}", config.listen))?;
    tracing::info!("listening on http://{}", listener.local_addr()?);

    axum::serve(listener, http_server::build_server(state))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            tracing::info!("shutting down");
        })
        .await?;
    Ok(())
}
