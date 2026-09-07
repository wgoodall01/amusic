//! One error type for every handler. Renders as JSON with the HTTP status inside.

use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::ctx::ReadOnly;
use crate::db::constraint_violation;
use crate::model::NameError;
use crate::model::queries::DeleteError;

/// The body of every error response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ErrorBody {
    /// The HTTP status, repeated.
    #[schema(example = 404)]
    pub status: u16,
    /// What went wrong, for a person.
    #[schema(example = "no comp cmp_01j5kq8x4v3nz9c0h2m6p7r8s0")]
    pub error: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// The request does not make sense: bad id, missing field, invalid handle.
    #[error("{0}")]
    BadRequest(String),
    /// No or invalid credential.
    #[error("{0}")]
    Unauthorized(String),
    /// Valid credential, but it may not do this.
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    /// A uniqueness or dependency rule refused the change.
    #[error("{0}")]
    Conflict(String),
    #[error("internal error: {0}")]
    Internal(#[from] anyhow::Error),
}

impl ApiError {
    pub fn not_found(what: &str, id: impl std::fmt::Display) -> Self {
        ApiError::NotFound(format!("no {what} {id}"))
    }

    pub fn status(&self) -> StatusCode {
        match self {
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        if let ApiError::Internal(err) = &self {
            tracing::error!(error = ?err, "request failed");
        }
        let body = Json(ErrorBody {
            status: status.as_u16(),
            error: self.to_string(),
        });
        let mut response = (status, body).into_response();
        if status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer"),
            );
        }
        response
    }
}

/// Constraint violations are the caller's problem (409); anything else from the database is ours.
fn from_db(err: impl std::error::Error + Send + Sync + 'static) -> ApiError {
    match constraint_violation(&err) {
        Some(msg) => ApiError::Conflict(msg),
        None => ApiError::Internal(err.into()),
    }
}

impl From<derepo::QueryError> for ApiError {
    fn from(err: derepo::QueryError) -> Self {
        match err {
            derepo::QueryError::NotFound => ApiError::NotFound("not found".into()),
            other => from_db(other),
        }
    }
}

impl From<derepo::SaveError> for ApiError {
    fn from(err: derepo::SaveError) -> Self {
        match err {
            derepo::SaveError::Validation(msg) => ApiError::BadRequest(msg),
            other => from_db(other),
        }
    }
}

impl From<derepo::sqlite::Error> for ApiError {
    fn from(err: derepo::sqlite::Error) -> Self {
        from_db(err)
    }
}

impl From<derepo::sqlite::rusqlite::Error> for ApiError {
    fn from(err: derepo::sqlite::rusqlite::Error) -> Self {
        from_db(err)
    }
}

impl From<ReadOnly> for ApiError {
    fn from(err: ReadOnly) -> Self {
        ApiError::Forbidden(err.to_string())
    }
}

impl From<NameError> for ApiError {
    fn from(err: NameError) -> Self {
        ApiError::BadRequest(err.to_string())
    }
}

impl From<DeleteError> for ApiError {
    fn from(err: DeleteError) -> Self {
        match err {
            DeleteError::InUse(msg) => ApiError::Conflict(msg),
            DeleteError::Db(e) => from_db(e),
        }
    }
}
