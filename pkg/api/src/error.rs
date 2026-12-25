use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;

/// An error and the HTTP status it becomes. `?` on anything else gives a 500.
#[derive(Debug)]
pub struct ApiError {
    pub inner: anyhow::Error,
    pub code: StatusCode,
}

pub type ApiResult<T> = Result<T, ApiError>;

/// What every failed request returns.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

impl ApiError {
    pub fn new(code: StatusCode, inner: impl Into<anyhow::Error>) -> Self {
        Self {
            inner: inner.into(),
            code,
        }
    }

    pub fn not_found(message: &'static str) -> Self {
        Self::new(StatusCode::NOT_FOUND, anyhow::anyhow!(message))
    }
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(err: E) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // The causes of a 500 are for the log: they can name files and queries
        let error = if self.code.is_server_error() {
            tracing::error!(status_code = %self.code, error = format!("{:#}", self.inner), "request failed");
            "Internal server error".to_string()
        } else {
            format!("{:#}", self.inner)
        };
        (self.code, Json(ErrorResponse { error })).into_response()
    }
}
