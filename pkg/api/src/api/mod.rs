//! The HTTP API, served under [`PREFIX`]. Each submodule owns one resource and contributes
//! its routes and their OpenAPI paths through a [`utoipa_axum::router::OpenApiRouter`].
//!
//! Handlers take a `ctx: Context` argument, which authenticates the request (see [`auth`]),
//! and return `Result<_, ApiError>`.

pub mod attributes;
pub mod auth;
pub mod comps;
pub mod error;
pub mod links;
pub mod nodes;
pub mod openapi;
pub mod recs;
pub mod search;
pub mod tags;

#[cfg(test)]
mod tests;

use tower_http::trace::TraceLayer;
use utoipa_axum::router::OpenApiRouter;

pub use error::{ApiError, ErrorBody};

use crate::ctx::Context;

/// Every route lives under this prefix.
pub const PREFIX: &str = "/api";

fn resources() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .merge(auth::router())
        .merge(comps::router())
        .merge(recs::router())
        .merge(tags::router())
        .merge(links::router())
        .merge(attributes::router())
        .merge(nodes::router())
        .merge(search::router())
        .merge(openapi::router())
}

fn prefixed() -> OpenApiRouter<Context> {
    OpenApiRouter::with_openapi(openapi::base()).nest(PREFIX, resources())
}

/// The OpenAPI document for the whole API, paths prefixed with `/api`.
pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut api = prefixed().into_openapi();
    openapi::finish(&mut api);
    api
}

/// The application, ready to serve.
pub fn router(ctx: Context) -> axum::Router {
    let (router, _) = prefixed().split_for_parts();
    router.layer(TraceLayer::new_for_http()).with_state(ctx)
}
