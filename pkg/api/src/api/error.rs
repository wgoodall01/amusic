//! Errors and arguments, as HTTP has them.

use crate::app::App;
use crate::context::Ctx;
use crate::error::Error;
use crate::model::LibraryId;
use axum::Json;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::str::FromStr;
use std::sync::Arc;
use utoipa::ToSchema;

/// What a failed request returns: a status, and a message.
#[derive(Debug)]
pub struct ApiError(StatusCode, String);

pub type ApiResult<T> = Result<T, ApiError>;

/// What every failed request returns.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

impl ApiError {
    pub fn new(code: StatusCode, message: impl Into<String>) -> Self {
        Self(code, message.into())
    }
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        let code = match &error {
            Error::Invalid(_) => StatusCode::BAD_REQUEST,
            Error::NotLoggedIn | Error::WrongToken | Error::WrongLogin => StatusCode::UNAUTHORIZED,
            Error::Forbidden(_)
            | Error::NotForApiKeys
            | Error::NotYourApiKey
            | Error::WrongPassword => StatusCode::FORBIDDEN,
            Error::NotFound(_) => StatusCode::NOT_FOUND,
            Error::BadLibrary(_) | Error::EmailTaken | Error::LastAdmin | Error::AlreadySetUp => {
                StatusCode::CONFLICT
            }
            Error::Internal(error) => {
                tracing::error!(error = format!("{error:#}"), "request failed");
                return Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error");
            }
        };
        Self::new(code, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let Self(code, error) = self;
        (code, Json(ErrorResponse { error })).into_response()
    }
}

/// A handler that takes one needs a login. Take it first, so that nothing else is said to a
/// stranger.
impl FromRequestParts<Arc<App>> for Ctx {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> ApiResult<Self> {
        Ok(Ctx::from_request(app.clone(), parts).await?)
    }
}

/// `Json` for requests, with errors like all our others.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> ApiResult<Self> {
        match Json::from_request(request, state).await {
            Ok(Json(body)) => Ok(Self(body)),
            Err(e) => Err(ApiError::new(e.status(), e.body_text())),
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
            Err(e) => Err(ApiError::new(e.status(), e.body_text())),
        }
    }
}

/// The id of a library, and of something in it.
pub struct InLibrary<T>(pub LibraryId, pub T);

impl<T: FromStr, S: Send + Sync> FromRequestParts<S> for InLibrary<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> ApiResult<Self> {
        let path = Path::<(String, String)>::from_request_parts(parts, state).await;
        let ids = path
            .ok()
            .and_then(|Path((library, id))| Some(Self(library.parse().ok()?, id.parse().ok()?)));
        ids.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No such id"))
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
            .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No such id"))
    }
}
