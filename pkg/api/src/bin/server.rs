use anyhow::{Context, Result};
use api::app::App;
use api::config::Config;
use api::http_server;
use api::service::user::needs_first_time_setup;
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
    let app = App::new(config.clone()).await?;
    if needs_first_time_setup(&app).await? {
        tracing::warn!("There are no users yet. The first person to open the app creates one");
    }
    let listener = TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("Failed to listen on {}", config.listen))?;
    tracing::info!("listening on http://{}", listener.local_addr()?);

    axum::serve(listener, http_server::build_server(app))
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
