use super::error::{ApiResult, Body, ErrorResponse, PathId};
use crate::context::Ctx;
use crate::player::{Action, PlayerId};
use crate::service::player::{self, PlayOn, PlayerEntry, PlayerInfo, UpdatePlayer};
use axum::Json;
use axum::http::StatusCode;

/// Lists the speakers and such that can play music, and what they're doing
///
/// All of them, by name: a house doesn't have that many. The server looks for them when it starts, and
/// every ten minutes.
#[utoipa::path(
    get,
    path = "/players",
    tag = "Player",
    operation_id = "listPlayers",
    responses((status = 200, body = Vec<PlayerInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn list(ctx: Ctx) -> ApiResult<Json<Vec<PlayerInfo>>> {
    Ok(Json(player::list(&ctx).await?))
}

/// Looks for players on the network, and lists them. Takes a few seconds
#[utoipa::path(
    post,
    path = "/players/refresh",
    tag = "Player",
    operation_id = "refreshPlayers",
    responses((status = 200, body = Vec<PlayerInfo>), (status = "default", body = ErrorResponse))
)]
pub async fn refresh(ctx: Ctx) -> ApiResult<Json<Vec<PlayerInfo>>> {
    Ok(Json(player::refresh(&ctx).await?))
}

/// Gets all of a player's queue. The player has to lead its group, if it's in one
#[utoipa::path(
    get,
    path = "/players/{player_id}/queue",
    tag = "Player",
    operation_id = "getPlayerQueue",
    params(("player_id" = PlayerId, Path)),
    responses((status = 200, body = Vec<PlayerEntry>), (status = "default", body = ErrorResponse))
)]
pub async fn queue(ctx: Ctx, PathId(id): PathId<PlayerId>) -> ApiResult<Json<Vec<PlayerEntry>>> {
    Ok(Json(player::queue(&id, &ctx).await?))
}

/// Plays something from a library, or adds it to the queue. The player has to lead its group
#[utoipa::path(
    post,
    path = "/players/{player_id}/play",
    tag = "Player",
    operation_id = "play",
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

/// Pauses, skips, and so on. The player has to lead its group
#[utoipa::path(
    post,
    path = "/players/{player_id}/control",
    tag = "Player",
    operation_id = "controlPlayer",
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
    path = "/players/{player_id}",
    tag = "Player",
    operation_id = "updatePlayer",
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
