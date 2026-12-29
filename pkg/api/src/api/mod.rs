//! The HTTP endpoints. A handler takes a request apart, calls one service, and puts together the
//! response.

use crate::app::App;
use crate::context::{Ctx, Permission};
use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use error::ApiResult;
use std::sync::Arc;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub mod api_key;
pub mod attr;
pub mod auth;
pub mod config;
pub mod error;
pub mod library;
pub mod log;
pub mod me;
pub mod media;
pub mod player;
pub mod rec;
pub mod system;
pub mod tag;
#[cfg(test)]
mod tests;
pub mod user;
mod watch;
pub mod work;

/// Everything under /api. A handler listed here is in the OpenAPI spec too.
///
/// One without a `Ctx` is for anyone, and says `security(())`, which shows in the spec.
pub fn router() -> OpenApiRouter<Arc<App>> {
    let auth = OpenApiRouter::new()
        .routes(routes!(auth::metadata))
        .routes(routes!(auth::first_time_setup))
        .routes(routes!(
            auth::get_password_reset,
            auth::complete_password_reset
        ))
        .routes(routes!(auth::log_in, auth::log_out))
        .routes(routes!(auth::log_in_as));
    let admin = OpenApiRouter::new()
        .routes(routes!(user::search))
        .routes(routes!(user::create))
        .routes(routes!(user::get, user::update, user::delete))
        .routes(routes!(user::set_password, user::remove_password))
        .routes(routes!(user::set_pin, user::remove_pin))
        .routes(routes!(user::create_password_reset))
        .routes(routes!(user::sessions, user::end_sessions))
        .routes(routes!(user::end_session))
        .routes(routes!(api_key::search))
        .routes(routes!(api_key::create))
        .routes(routes!(api_key::get, api_key::update, api_key::delete))
        .routes(routes!(config::list))
        .routes(routes!(config::set, config::reset))
        .routes(routes!(system::server))
        .routes(routes!(system::ffmpeg))
        .routes(routes!(log::get))
        .routes(routes!(log::changes))
        .routes(routes!(player::protocols))
        .routes(routes!(player::update_protocol))
        .routes(routes!(player::restart))
        .routes(routes!(library::create))
        .routes(routes!(library::refresh))
        .routes(routes!(library::update, library::delete))
        .routes(routes!(library::fork))
        .routes(routes!(library::replace_with));
    let v1 = OpenApiRouter::new()
        .routes(routes!(system::health))
        .routes(routes!(system::version))
        .routes(routes!(me::get, me::update))
        .routes(routes!(me::set_password))
        .routes(routes!(me::set_pin))
        .routes(routes!(me::sessions, me::end_sessions))
        .routes(routes!(me::end_session))
        .routes(routes!(library::search))
        .routes(routes!(library::get))
        .routes(routes!(media::get))
        .routes(routes!(player::list))
        .routes(routes!(player::changes))
        .routes(routes!(player::update))
        .routes(routes!(player::queue))
        .routes(routes!(player::play))
        .routes(routes!(player::tracks_to_play))
        .routes(routes!(player::control))
        .routes(routes!(player::wake))
        .routes(routes!(attr::config))
        .routes(routes!(attr::create))
        .routes(routes!(attr::get, attr::update, attr::delete))
        .routes(routes!(work::search))
        .routes(routes!(work::get))
        .routes(routes!(work::related))
        .routes(routes!(rec::search))
        .routes(routes!(rec::get))
        .routes(routes!(rec::related))
        .routes(routes!(tag::search))
        .routes(routes!(tag::get))
        .nest("/admin", admin);
    OpenApiRouter::new().nest("/auth", auth).nest("/v1", v1)
}

/// Only lets admins into /api/v1/admin, whatever a handler in there does. The services check too.
pub async fn guard_admin(
    State(app): State<Arc<App>>,
    request: Request,
    next: Next,
) -> ApiResult<Response> {
    let route = request.extensions().get::<MatchedPath>();
    if !route.is_some_and(|route| route.as_str().starts_with("/api/v1/admin/")) {
        return Ok(next.run(request).await);
    }
    let (parts, body) = request.into_parts();
    let ctx = Ctx::from_request(app, &parts).await?;
    if let Err(error) = ctx.require_permission(&[Permission::Admin]).await {
        // Otherwise the handler does
        ctx.log_who();
        return Err(error.into());
    }
    Ok(next.run(Request::from_parts(parts, body)).await)
}
