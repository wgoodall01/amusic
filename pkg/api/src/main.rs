//! The amusic server. Serves the API under `/api` from an app directory holding
//! `config.toml` and `catalog.sqlite3`.

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser, Debug)]
#[command(name = "amusic", version, about = "amusic server")]
struct Args {
    /// Directory holding config.toml and catalog.sqlite3.
    #[arg(long, default_value = ".", env = "AMUSIC_APP_DIR")]
    app_dir: PathBuf,
    /// Override the listen address from config.toml.
    #[arg(long)]
    listen: Option<std::net::SocketAddr>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=info".into()),
        )
        .init();
    let args = Args::parse();
    let ctx = amusic_api::Context::from_app_dir(&args.app_dir).await?;
    let listen = args.listen.unwrap_or(ctx.config.server.listen);
    if ctx.config.auth.is_empty() {
        tracing::warn!("config.toml has no [[auth]] entries; every request will be rejected");
    }
    if ctx.config.server.jwt_secret.is_none() {
        tracing::warn!("no server.jwt_secret in config.toml; tokens will not survive a restart");
    }
    let app = amusic_api::api::router(ctx);
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!("listening on http://{listen}{}", amusic_api::api::PREFIX);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
