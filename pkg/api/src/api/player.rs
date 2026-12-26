use super::error::{ApiResult, Body, ErrorResponse, PathId};
use crate::app::App;
use crate::context::Ctx;
use crate::error::Result;
use crate::player::{Action, PlayerId, Seen};
use crate::service::player::{
    self, MediaPlayerInfo, PlayOn, PlayerChange, PlayerEntry, PlayerInfo, TracksToPlay,
    UpdateMediaPlayer, UpdatePlayer,
};
use axum::Json;
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::response::sse::{self, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

/// How often to check that whoever listens is still allowed to. It also keeps their session alive.
const CHECK_LOGIN: Duration = Duration::from_secs(60);

/// Lists the speakers and such that can play music, and what they're doing
///
/// All that are on the network now, by name: a house doesn't have that many.
#[utoipa::path(
    get,
    path = "/player",
    tag = "Player",
    operation_id = "player_list",
    responses((status = 200, body = Vec<PlayerInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn list(ctx: Ctx) -> ApiResult<Json<Vec<PlayerInfo>>> {
    Ok(Json(player::list(&ctx).await?))
}

/// Says what the players are doing, and then whatever changes, until the server shuts down
///
/// Server-sent events, each with a `PlayerChange` as its data. It begins with all the players, so after
/// losing the connection, open another and forget what was before.
#[utoipa::path(
    get,
    path = "/player/watch",
    tag = "Player",
    operation_id = "player_watch",
    responses(
        (status = 200, content_type = "text/event-stream", body = PlayerChange),
        (status = "default", body = ErrorResponse),
    )
)]
pub async fn changes(
    State(app): State<Arc<App>>,
    request: Request,
) -> ApiResult<Sse<impl Stream<Item = Result<sse::Event, axum::Error>>>> {
    let (request, _) = request.into_parts();
    let mut listener = Listener {
        ctx: Ctx::from_request(app.clone(), &request).await?,
        check_at: Instant::now() + CHECK_LOGIN,
        seen: Seen::default(),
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
    let changes = stream::once(async { first }).chain(rest);
    let events = changes.flat_map(stream::iter);
    let events = events.map(|change| sse::Event::default().json_data(change));
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

struct Listener {
    app: Arc<App>,
    request: Parts,
    ctx: Ctx,
    check_at: Instant,
    seen: Seen,
}

impl Listener {
    async fn next(&mut self) -> Result<Vec<PlayerChange>> {
        loop {
            let changes = player::changes(&mut self.seen, &self.ctx);
            if let Ok(changes) = timeout_at(self.check_at, changes).await {
                return changes;
            }
            self.ctx = Ctx::from_request(self.app.clone(), &self.request).await?;
            self.check_at = Instant::now() + CHECK_LOGIN;
        }
    }
}

/// Lists the protocols that players speak, and how the server follows the players of each
#[utoipa::path(
    get,
    path = "/media_player",
    tag = "Player",
    operation_id = "admin_media_player_list",
    responses((status = 200, body = Vec<MediaPlayerInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn protocols(ctx: Ctx) -> ApiResult<Json<Vec<MediaPlayerInfo>>> {
    Ok(Json(player::protocols(&ctx).await?))
}

/// Turns a protocol on or off
///
/// The players of one that's off are gone from amusic. What they play goes on.
#[utoipa::path(
    patch,
    path = "/media_player/{protocol_id}",
    tag = "Player",
    operation_id = "admin_media_player_update",
    params(("protocol_id" = String, Path, example = "sonos")),
    request_body = UpdateMediaPlayer,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn update_protocol(
    mut ctx: Ctx,
    Path(protocol_id): Path<String>,
    Body(body): Body<UpdateMediaPlayer>,
) -> ApiResult<StatusCode> {
    player::update_protocol(&protocol_id, body, &mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Looks for every player again, from the beginning
#[utoipa::path(
    post,
    path = "/media_player/restart",
    tag = "Player",
    operation_id = "admin_media_player_restart",
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn restart(ctx: Ctx) -> ApiResult<StatusCode> {
    player::restart(&ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Gets all of a player's queue. The player has to lead its group, if it's in one
#[utoipa::path(
    get,
    path = "/player/{player_id}/queue",
    tag = "Player",
    operation_id = "player_queue_get",
    params(("player_id" = PlayerId, Path)),
    responses((status = 200, body = Vec<PlayerEntry>), (status = "default", body = ErrorResponse))
)]
pub async fn queue(ctx: Ctx, PathId(id): PathId<PlayerId>) -> ApiResult<Json<Vec<PlayerEntry>>> {
    Ok(Json(player::queue(&id, &ctx).await?))
}

/// Plays something from a library, or adds it to the queue. The player has to lead its group
#[utoipa::path(
    post,
    path = "/player/{player_id}/play",
    tag = "Player",
    operation_id = "player_play",
    params(("player_id" = PlayerId, Path)),
    request_body = PlayOn,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn play(
    ctx: Ctx,
    PathId(id): PathId<PlayerId>,
    Body(body): Body<PlayOn>,
) -> ApiResult<StatusCode> {
    player::play(&id, body, &ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Lists the tracks that `play` would, for a device that plays them by itself
///
/// It changes nothing, so `when` doesn't matter. The music of each is at `/media`.
#[utoipa::path(
    post,
    path = "/tracks_to_play",
    tag = "Player",
    operation_id = "tracks_to_play_list",
    request_body = PlayOn,
    responses((status = 200, body = TracksToPlay), (status = "default", body = ErrorResponse))
)]
pub async fn tracks_to_play(ctx: Ctx, Body(body): Body<PlayOn>) -> ApiResult<Json<TracksToPlay>> {
    Ok(Json(player::tracks_to_play(body, &ctx).await?))
}

/// Pauses, skips, and so on. The player has to lead its group
#[utoipa::path(
    post,
    path = "/player/{player_id}/control",
    tag = "Player",
    operation_id = "player_control",
    params(("player_id" = PlayerId, Path)),
    request_body = Action,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn control(
    ctx: Ctx,
    PathId(id): PathId<PlayerId>,
    Body(action): Body<Action>,
) -> ApiResult<StatusCode> {
    player::control(&id, action, &ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Changes a player's volume or its group. What's absent stays the same
#[utoipa::path(
    patch,
    path = "/player/{player_id}",
    tag = "Player",
    operation_id = "player_update",
    params(("player_id" = PlayerId, Path)),
    request_body = UpdatePlayer,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn update(
    ctx: Ctx,
    PathId(id): PathId<PlayerId>,
    Body(body): Body<UpdatePlayer>,
) -> ApiResult<StatusCode> {
    player::update(&id, body, &ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whatever a player that we follow wants to tell us, with `NOTIFY`.
pub const CALLBACK: &str = "/player/callback/{protocol_id}/{token}";

/// Weird: players can't log in. The token stands for that.
pub async fn callback(
    State(app): State<Arc<App>>,
    Path((protocol_id, token)): Path<(String, String)>,
    method: Method,
    body: String,
) -> ApiResult<StatusCode> {
    if method.as_str() != "NOTIFY" {
        return Ok(StatusCode::METHOD_NOT_ALLOWED);
    }
    app.players.callback(&protocol_id, &token, body)?;
    Ok(StatusCode::OK)
}
