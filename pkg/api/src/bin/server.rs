use anyhow::{Context, Result};
use api::app::App;
use api::env::Env;
use api::http_server;
use api::service::player;
use api::service::user::needs_first_time_setup;
use std::io::IsTerminal;
use std::net::SocketAddr;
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

    let env = Env::try_from_env()?;
    let mut terminate = signal(SignalKind::terminate())?;
    let app = App::new(env.clone()).await?;
    if needs_first_time_setup(&app).await? {
        tracing::warn!("There are no users yet. The first person to open the app creates one");
    }
    let listener = TcpListener::bind(env.listen)
        .await
        .with_context(|| format!("Failed to listen on {}", env.listen))?;
    let looking = app.clone();
    tokio::spawn(async move { player::keep_looking(&looking).await });
    tracing::info!("listening on http://{}", listener.local_addr()?);

    axum::serve(
        listener,
        http_server::build_server(app).into_make_service_with_connect_info::<SocketAddr>(),
    )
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
