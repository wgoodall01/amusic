use crate::api;
use crate::config::Config;
use crate::error::ApiError;
use axum::Router;
use axum::extract::{FromRef, MatchedPath, Request};
use axum::response::Response;
use std::time::Duration;
use tower_http::trace::TraceLayer;
use tracing::Span;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

/// Shared by all handlers.
#[derive(Clone)]
pub struct AppState {
    pub config: Config,
}

impl FromRef<AppState> for Config {
    fn from_ref(state: &AppState) -> Self {
        state.config.clone()
    }
}

#[derive(OpenApi)]
#[openapi(
    info(title = "amusic", description = "A music library built around compositions and recordings."),
    tags((name = "System", description = "The server itself"))
)]
struct ApiDoc;

fn routes() -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let mut openapi = ApiDoc::openapi();
    openapi.info.license = None; // utoipa fills in an empty one
    OpenApiRouter::with_openapi(openapi)
        .nest("/api/v1", api::router())
        .split_for_parts()
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    routes().1
}

pub fn build_server(config: Config) -> Router {
    let (router, openapi) = routes();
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
        .with_state(AppState { config })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::StatusCode;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use std::path::Path;
    use tower::ServiceExt;

    async fn get(app_dir: &Path, media_dir: &Path, path: &str) -> (StatusCode, Value) {
        let config = Config {
            listen: ([127, 0, 0, 1], 0).into(),
            app_dir: app_dir.into(),
            media_dir: media_dir.into(),
        };
        let request = Request::get(path).body(Body::empty()).unwrap();
        let response = build_server(config).oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn health_checks_the_folders() {
        let dir = tempfile::tempdir().unwrap();
        let (status, body) = get(dir.path(), dir.path(), "/api/v1/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "healthy");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        let (status, body) = get(dir.path(), Path::new("/nowhere"), "/api/v1/health").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            json!({"status": "unhealthy", "app_dir": "healthy", "media_dir": "unhealthy"})
        );
    }

    #[tokio::test]
    async fn unknown_endpoints_are_json_errors() {
        let (status, body) = get(Path::new("/"), Path::new("/"), "/api/v1/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, json!({"error": "No such endpoint"}));
    }

    #[tokio::test]
    async fn the_spec_is_served() {
        let (status, body) = get(Path::new("/"), Path::new("/"), "/api/openapi.json").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, serde_json::to_value(openapi()).unwrap());
        assert_eq!(
            body["paths"]["/api/v1/health"]["get"]["operationId"],
            "getHealth"
        );
    }
}
