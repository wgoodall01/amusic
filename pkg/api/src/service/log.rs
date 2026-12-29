//! What the server logged, for admins.

use crate::context::{Ctx, Permission};
use crate::error::Result;
use crate::log::{LogPage, LogRange};
use serde::Deserialize;
use std::time::Duration;
use tokio::time::{Instant, sleep_until};
use utoipa::IntoParams;

/// There's at most one notice in this time, however much is logged.
const EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LogPageRef {
    /// The first line to get, by its `seq`.
    #[serde(default)]
    #[param(default = 0)]
    pub lo: u64,
    /// The one after the last. Without it, there's no end.
    pub hi: Option<u64>,
}

pub async fn get(page: LogPageRef, ctx: &Ctx) -> Result<LogPage> {
    ctx.require_permission(&[Permission::Admin]).await?;
    Ok(ctx.app().logs.page(page.lo, page.hi))
}

/// The last notice that somebody got, and when.
#[derive(Default)]
pub struct LogSeen(Option<(LogRange, Instant)>);

/// Waits until there's more than `seen` has seen. The first time, it doesn't wait. If the caller gives up
/// waiting, nothing is lost.
pub async fn wait(seen: &mut LogSeen, ctx: &Ctx) -> Result<LogRange> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let logs = &ctx.app().logs;
    if let Some((last, at)) = seen.0 {
        sleep_until(at + EVERY).await;
        // It only ends with the buffer, which we have
        let _ = logs.watch().wait_for(|next| *next != last.next_seq).await;
    }
    let range = logs.range();
    seen.0 = Some((range, Instant::now()));
    Ok(range)
}
