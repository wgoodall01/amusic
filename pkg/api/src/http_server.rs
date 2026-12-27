use crate::api;
use crate::api::error::ApiError;
use crate::app::App;
use crate::model::LibraryId;
use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::Response;
use std::sync::Arc;
use std::time::Instant;
use tower_http::trace::TraceLayer;
use tracing::Span;
use tracing::field::Empty;
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;
use uuid::Uuid;

#[derive(OpenApi)]
#[openapi(
    info(title = "amusic", description = "A music library built around works and recordings."),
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
        .layer(from_fn(log_request))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(request_span)
                .on_request(())
                .on_response(()),
        )
        .with_state(app)
}

/// Around everything that a request does. `Ctx::log_who` says who's asking, once we know.
fn request_span(request: &Request) -> Span {
    let path = route(request);
    let parts = path.split('/').zip(request.uri().path().split('/'));
    let library_id = parts
        .filter(|(name, _)| *name == "{library_id}")
        .find_map(|(_, id)| id.parse::<LibraryId>().ok());
    tracing::info_span!(
        "request",
        request_id = %Uuid::new_v4(),
        method = %request.method(),
        path,
        user_id = Empty,
        api_key_id = Empty,
        library_id = library_id.map(tracing::field::display),
    )
}

/// For a request whose library isn't in its path.
pub fn log_library(id: LibraryId) {
    Span::current().record("library_id", tracing::field::display(id));
}

/// The path without what's in it, such as `/api/v1/library/{library_id}`.
fn route(request: &Request) -> &str {
    let route = request.extensions().get::<MatchedPath>();
    route.map_or(request.uri().path(), MatchedPath::as_str)
}

/// Says what came of a request, if it was to change something or a player getting its music. The others
/// are many, and only matter when they fail.
async fn log_request(request: Request, next: Next) -> Response {
    let path = route(&request);
    // Or reading the log would add to it, and there'd always be more to read
    let is_log = path.starts_with("/api/v1/admin/log");
    let matters = !request.method().is_safe() || path.starts_with("/api/v1/media/");
    let began = Instant::now();
    let response = next.run(request).await;
    let status_code = response.status().as_u16();
    let latency_ms = began.elapsed().as_millis() as u64;
    if is_log {
    } else if matters {
        tracing::info!(status_code, latency_ms, "finished");
    } else {
        tracing::debug!(status_code, latency_ms, "finished");
    }
    response
}
