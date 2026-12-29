use super::error::{ApiResult, ErrorResponse, Params};
use super::watch::{Feed, watch};
use crate::app::App;
use crate::context::Ctx;
use crate::error::Result;
use crate::log::{LogPage, LogRange};
use crate::service::log::{self, LogPageRef, LogSeen};
use axum::Json;
use axum::extract::{Request, State};
use axum::response::IntoResponse;
use std::sync::Arc;

/// Gets what the server logged, from the oldest to the newest
///
/// Only the newest lines are kept, up to the setting `log.buffer_size_bytes`, until the server stops.
#[utoipa::path(
    get,
    path = "/log",
    tag = "System",
    operation_id = "admin_log_get",
    params(LogPageRef),
    responses((status = 200, body = LogPage), (status = "default", body = ErrorResponse))
)]
pub async fn get(ctx: Ctx, Params(page): Params<LogPageRef>) -> ApiResult<Json<LogPage>> {
    Ok(Json(log::get(page, &ctx).await?))
}

/// Says when there's more in the log, at most once a second
///
/// Server-sent events, each with a `LogRange` as its data, and the first one at once. To miss nothing, get
/// the lines after the last one you have each time, also after losing the connection. If `first_seq` is
/// higher than that, some were dropped. If `boot_id` changed, begin again from 0.
#[utoipa::path(
    get,
    path = "/log/watch",
    tag = "System",
    operation_id = "admin_log_watch",
    responses(
        (status = 200, content_type = "text/event-stream", body = LogRange),
        (status = "default", body = ErrorResponse),
    )
)]
pub async fn changes(
    State(app): State<Arc<App>>,
    request: Request,
) -> ApiResult<impl IntoResponse + use<>> {
    watch(app, request, LogSeen::default()).await
}

impl Feed for LogSeen {
    type Item = LogRange;

    async fn next(&mut self, ctx: &Ctx) -> Result<Vec<LogRange>> {
        Ok(vec![log::wait(self, ctx).await?])
    }
}
