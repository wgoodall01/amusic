use crate::api;
use crate::config::Config;
use crate::db;
use crate::error::ApiError;
use anyhow::Result;
use axum::Router;
use axum::extract::{FromRef, MatchedPath, Request};
use axum::response::Response;
use derepo::sqlite::Connection;
use std::time::Duration;
use tower_http::trace::TraceLayer;
use tracing::Span;
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

/// Shared by all handlers.
#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    pub db: Connection,
}

impl AppState {
    /// Opens the database, and creates it the first time.
    pub async fn new(config: Config) -> Result<Self> {
        let db = db::open(&config.app_dir).await?;
        Ok(Self { config, db })
    }
}

impl FromRef<AppState> for Connection {
    fn from_ref(state: &AppState) -> Self {
        state.db.clone()
    }
}

impl FromRef<AppState> for Config {
    fn from_ref(state: &AppState) -> Self {
        state.config.clone()
    }
}

#[derive(OpenApi)]
#[openapi(
    info(title = "amusic", description = "A music library built around compositions and recordings."),
    tags(
        (name = "System", description = "The server itself"),
        (name = "Login", description = "Logging in, and who you are"),
        (name = "User", description = "People who can log in"),
        (name = "API key", description = "Keys for programs"),
    ),
    modifiers(&BearerAuth),
    security(("bearer" = [])),
)]
struct ApiDoc;

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let mut http = Http::new(HttpAuthScheme::Bearer);
        http.description = Some("A session token, or an API key".into());
        let components = openapi.components.get_or_insert_default();
        components.add_security_scheme("bearer", SecurityScheme::Http(http));
    }
}

fn routes(state: Option<&AppState>) -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let mut openapi = ApiDoc::openapi();
    openapi.info.license = None; // utoipa fills in an empty one
    OpenApiRouter::with_openapi(openapi)
        .nest("/api", api::router(state))
        .split_for_parts()
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    routes(None).1
}

pub fn build_server(state: AppState) -> Router {
    let (router, openapi) = routes(Some(&state));
    router
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", openapi))
        .fallback(async || ApiError::not_found("No such endpoint"))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request| {
                    let path = request.extensions().get::<MatchedPath>();
                    let path = path.map_or(request.uri().path(), MatchedPath::as_str);
                    tracing::info_span!("request", method = %request.method(), name = %path)
                })
                .on_response(|response: &Response, latency: Duration, _: &Span| {
                    let status_code = response.status().as_u16();
                    tracing::debug!(status_code, latency_ms = latency.as_millis(), "finished");
                }),
        )
        .with_state(state)
}
