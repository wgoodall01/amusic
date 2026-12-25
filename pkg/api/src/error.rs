use axum::Json;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use derepo::sqlite::{self, rusqlite};
use derepo::{DatabaseError, SaveError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::str::FromStr;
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

    pub fn bad_request(message: &'static str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, anyhow::anyhow!(message))
    }

    pub fn unauthorized(message: &'static str) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, anyhow::anyhow!(message))
    }

    pub fn forbidden(message: &'static str) -> Self {
        Self::new(StatusCode::FORBIDDEN, anyhow::anyhow!(message))
    }

    pub fn not_found(message: &'static str) -> Self {
        Self::new(StatusCode::NOT_FOUND, anyhow::anyhow!(message))
    }

    pub fn conflict(message: &'static str) -> Self {
        Self::new(StatusCode::CONFLICT, anyhow::anyhow!(message))
    }

    /// For saving something that has to be unique.
    pub fn conflict_if_taken(message: &'static str) -> impl FnOnce(SaveError) -> Self {
        move |error| match &error {
            SaveError::Database(DatabaseError::Sqlite(sqlite::Error::Sqlite(
                rusqlite::Error::SqliteFailure(e, _),
            ))) if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE => {
                Self::conflict(message)
            }
            _ => error.into(),
        }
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

/// `Json` for requests, with errors like all our others.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> ApiResult<Self> {
        match Json::from_request(request, state).await {
            Ok(Json(body)) => Ok(Self(body)),
            Err(e) => Err(ApiError::new(e.status(), anyhow::anyhow!(e.body_text()))),
        }
    }
}

/// `Query`, with errors like all our others.
pub struct Params<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> ApiResult<Self> {
        match Query::from_request_parts(parts, state).await {
            Ok(Query(params)) => Ok(Self(params)),
            Err(e) => Err(ApiError::new(e.status(), anyhow::anyhow!(e.body_text()))),
        }
    }
}

/// The id in a path. Something that can't be an id isn't found, like an id that doesn't exist.
pub struct PathId<T>(pub T);

impl<T: FromStr, S: Send + Sync> FromRequestParts<S> for PathId<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> ApiResult<Self> {
        let path = Path::<String>::from_request_parts(parts, state).await;
        let id = path.ok().and_then(|Path(id)| id.parse().ok());
        id.map(Self)
            .ok_or_else(|| ApiError::not_found("No such id"))
    }
}
