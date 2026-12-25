use crate::http_server::AppState;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub mod system;

/// Everything under /api/v1. A handler listed here is in the OpenAPI spec too.
pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(system::health))
        .routes(routes!(system::version))
}
