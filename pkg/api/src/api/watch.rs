//! Server-sent events: a response that goes on, until the server shuts down.

use super::error::ApiResult;
use crate::app::App;
use crate::context::Ctx;
use crate::error::Result;
use axum::extract::Request;
use axum::http::request::Parts;
use axum::response::sse::{self, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

/// How often to check that whoever listens is still allowed to. It also keeps their session alive.
const CHECK_LOGIN: Duration = Duration::from_secs(60);

pub trait Feed: Send + 'static {
    type Item: Serialize + Send + 'static;

    /// Waits for what comes next. It checks permissions, and loses nothing if we stop waiting.
    fn next(&mut self, ctx: &Ctx) -> impl Future<Output = Result<Vec<Self::Item>>> + Send;
}

pub async fn watch<F: Feed>(
    app: Arc<App>,
    request: Request,
    feed: F,
) -> ApiResult<Sse<impl Stream<Item = Result<sse::Event, axum::Error>> + use<F>>> {
    let (request, _) = request.into_parts();
    let ctx = Ctx::from_request(app.clone(), &request).await?;
    ctx.log_who();
    let mut listener = Listener {
        ctx,
        check_at: Instant::now() + CHECK_LOGIN,
        feed,
        request,
        app,
    };
    // While a refusal can still be an ordinary response
    let first = listener.next().await?;
    let rest = stream::unfold(listener, async |mut listener| {
        let shutdown = listener.app.shutdown.clone();
        let next = shutdown.run_until_cancelled(listener.next()).await?;
        // They have to log in again, and find that out when they reconnect
        Some((next.ok()?, listener))
    });
    let items = stream::once(async { first }).chain(rest);
    let events = items.flat_map(stream::iter);
    let events = events.map(|item| sse::Event::default().json_data(item));
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

struct Listener<F> {
    app: Arc<App>,
    request: Parts,
    ctx: Ctx,
    check_at: Instant,
    feed: F,
}

impl<F: Feed> Listener<F> {
    async fn next(&mut self) -> Result<Vec<F::Item>> {
        loop {
            if let Ok(items) = timeout_at(self.check_at, self.feed.next(&self.ctx)).await {
                return items;
            }
            self.ctx = Ctx::from_request(self.app.clone(), &self.request).await?;
            self.check_at = Instant::now() + CHECK_LOGIN;
        }
    }
}
