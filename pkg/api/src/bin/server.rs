use anyhow::{Context, Result};
use api::app::{App, GRACE};
use api::args::Args;
use api::http_server;
use api::log::{DEFAULT_FILTER, DEFAULT_PRINTED, LogBuffer};
use api::service::user::needs_first_time_setup;
use clap::Parser;
use std::io::IsTerminal;
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::sleep;
use tracing_subscriber::filter::{FilterExt, LevelFilter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let filter =
        |default| EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    let logs = LogBuffer::default();
    let printed = tracing_subscriber::fmt::layer().with_ansi(std::io::stdout().is_terminal());
    tracing_subscriber::registry()
        .with(printed.with_filter(filter(DEFAULT_PRINTED)))
        .with(
            logs.clone()
                .with_filter(filter(DEFAULT_FILTER).and(LevelFilter::DEBUG)),
        )
        .init();
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new({
        let logs = logs.clone();
        move |panic| {
            print(panic);
            let message = panic.payload_as_str().unwrap_or("it didn't say why");
            let location = panic.location().map(ToString::to_string);
            logs.panicked(message.into(), location.unwrap_or_default());
        }
    }));
    let result = serve(args, logs.clone()).await;
    if let Err(error) = &result {
        api::fatal!("the server failed: {error:#}");
    }
    logs.close();
    result
}

async fn serve(args: Args, logs: LogBuffer) -> Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        app_dir = %args.app_dir.display(),
        media_root = %args.media_root.display(),
        "starting"
    );
    let app = App::new(args.clone(), logs).await?;
    if needs_first_time_setup(&app).await? {
        tracing::info!("there are no users yet. The first person to open the app creates one");
    }
    let listener = TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("Failed to listen on {}", args.listen))?;
    let running = app.clone();
    let running = tokio::spawn(async move { running.run().await });
    tracing::info!("listening on http://{}", listener.local_addr()?);

    let shutdown = app.shutdown.clone();
    tokio::spawn({
        let shutdown = shutdown.clone();
        async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            // First, since logging panics if nobody reads the output any more
            shutdown.cancel();
            tracing::info!("shutting down");
        }
    });
    let service = http_server::build_server(app);
    let service = service.into_make_service_with_connect_info::<SocketAddr>();
    let serving = axum::serve(listener, service)
        .with_graceful_shutdown(shutdown.clone().cancelled_owned())
        .into_future();
    let too_late = async {
        shutdown.cancelled().await;
        sleep(GRACE).await;
    };
    tokio::select! {
        served = serving => served?,
        // Such as somebody who's still getting a long file
        () = too_late => tracing::warn!("some requests didn't end in time"),
    }
    running.await?;
    tracing::info!("stopped");
    Ok(())
}
