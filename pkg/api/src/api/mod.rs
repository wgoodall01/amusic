//! The HTTP endpoints. A handler takes a request apart, calls one service, and puts together the
//! response.

use crate::app::App;
use std::sync::Arc;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub mod api_key;
pub mod auth;
pub mod comp;
pub mod error;
pub mod library;
pub mod me;
pub mod rec;
pub mod release;
pub mod system;
pub mod tag;
#[cfg(test)]
mod tests;
pub mod user;

/// Everything under /api. A handler listed here is in the OpenAPI spec too.
///
/// One without a `Ctx` is for anyone, and says `security(())`, which shows in the spec.
pub fn router() -> OpenApiRouter<Arc<App>> {
    let auth = OpenApiRouter::new()
        .routes(routes!(auth::metadata))
        .routes(routes!(auth::first_time_setup))
        .routes(routes!(auth::log_in, auth::log_out));
    let v1 = OpenApiRouter::new()
        .routes(routes!(system::health))
        .routes(routes!(system::version))
        .routes(routes!(me::get))
        .routes(routes!(me::set_password))
        .routes(routes!(user::search))
        .routes(routes!(user::create))
        .routes(routes!(user::get, user::update, user::delete))
        .routes(routes!(api_key::search))
        .routes(routes!(api_key::create))
        .routes(routes!(api_key::get, api_key::update, api_key::delete))
        .routes(routes!(library::search))
        .routes(routes!(library::create))
        .routes(routes!(library::refresh))
        .routes(routes!(library::get, library::update, library::delete))
        .routes(routes!(library::fork))
        .routes(routes!(library::replace_with))
        .routes(routes!(comp::search))
        .routes(routes!(comp::get))
        .routes(routes!(rec::search))
        .routes(routes!(rec::get))
        .routes(routes!(release::search))
        .routes(routes!(release::get))
        .routes(routes!(tag::search))
        .routes(routes!(tag::get));
    OpenApiRouter::new().nest("/auth", auth).nest("/v1", v1)
}
