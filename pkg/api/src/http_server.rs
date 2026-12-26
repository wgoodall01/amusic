use crate::api;
use crate::api::error::ApiError;
use crate::app::App;
use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::response::Response;
use std::sync::Arc;
use std::time::Duration;
use tower_http::trace::TraceLayer;
use tracing::Span;
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

#[derive(OpenApi)]
#[openapi(
    info(title = "amusic", description = "A music library built around compositions and recordings."),
    tags(
        (name = "System", description = "The server itself"),
        (name = "Login", description = "Logging in and out"),
        (name = "Me", description = "Your own account"),
        (name = "User", description = "People who can log in"),
        (name = "API key", description = "Keys for programs"),
        (name = "Setting", description = "How the server behaves"),
        (name = "Library", description = "Collections of music, each in a file of its own"),
        (name = "Media", description = "The music itself, for players"),
        (name = "Player", description = "Speakers and such, which play the music"),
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

fn routes() -> (Router<Arc<App>>, utoipa::openapi::OpenApi) {
    let mut openapi = ApiDoc::openapi();
    openapi.info.license = None; // utoipa fills in an empty one
    OpenApiRouter::with_openapi(openapi)
        .nest("/api", api::router())
        .split_for_parts()
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    routes().1
}

pub fn build_server(app: Arc<App>) -> Router {
    let (router, openapi) = routes();
    router
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", openapi))
        .fallback(async || ApiError::new(StatusCode::NOT_FOUND, "No such endpoint"))
        .layer(from_fn_with_state(app.clone(), api::guard_admin))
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
        .with_state(app)
}
