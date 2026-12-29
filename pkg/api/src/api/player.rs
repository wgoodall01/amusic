use super::error::{ApiResult, Body, ErrorResponse, PathId};
use super::watch::{Feed, watch};
use crate::app::App;
use crate::context::Ctx;
use crate::error::Result;
use crate::http_server::log_library;
use crate::player::{Action, PlayerId, WatchCursor};
use crate::service::player::{
    self, MediaPlayerInfo, PlayOn, PlayerChange, PlayerInfo, PlayerQueue, TracksToPlay,
    UpdateMediaPlayer, UpdatePlayer,
};
use axum::Json;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use std::sync::Arc;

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
) -> ApiResult<impl IntoResponse + use<>> {
    watch(app, request, WatchCursor::default()).await
}

impl Feed for WatchCursor {
    type Item = PlayerChange;

    async fn next(&mut self, ctx: &Ctx) -> Result<Vec<PlayerChange>> {
        player::changes(self, ctx).await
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
    responses((status = 200, body = PlayerQueue), (status = "default", body = ErrorResponse))
)]
pub async fn queue(ctx: Ctx, PathId(id): PathId<PlayerId>) -> ApiResult<Json<PlayerQueue>> {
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
    log_library(body.library_id);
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
    log_library(body.library_id);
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

/// Wakes a player that's asleep, and answers once it's awake
///
/// That takes a few seconds. After 20 it gives up.
#[utoipa::path(
    post,
    path = "/player/{player_id}/wake",
    tag = "Player",
    operation_id = "player_wake",
    params(("player_id" = PlayerId, Path)),
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn wake(ctx: Ctx, PathId(id): PathId<PlayerId>) -> ApiResult<StatusCode> {
    player::wake(&id, &ctx).await?;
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
