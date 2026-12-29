//! Errors and arguments, as HTTP has them.

use crate::app::App;
use crate::context::{Client, Ctx};
use crate::error::Error;
use crate::model::LibraryId;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::convert::Infallible;
use std::str::FromStr;
use std::sync::Arc;
use utoipa::ToSchema;

/// What a failed request returns: a status, and a message.
#[derive(Debug)]
pub struct ApiError(StatusCode, String);

/// Left in a response's extensions for the log.
#[derive(Clone)]
pub struct Refusal(pub String);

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
            Error::Invalid(_) | Error::BadSetting(_) => StatusCode::BAD_REQUEST,
            Error::NotLoggedIn | Error::WrongToken | Error::WrongLogin | Error::WrongPin => {
                StatusCode::UNAUTHORIZED
            }
            Error::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            Error::Forbidden(_)
            | Error::NotForApiKeys
            | Error::WrongPassword
            | Error::NoHomeScreen => StatusCode::FORBIDDEN,
            Error::NotFound(_) | Error::WrongResetCode => StatusCode::NOT_FOUND,
            Error::BadLibrary(_)
            | Error::AttrTaken
            | Error::EmailTaken
            | Error::UserDisabled
            | Error::LastAdmin
            | Error::AlreadySetUp
            | Error::NotLeader
            | Error::PlayerAsleep
            | Error::PlayerHasNoQueue
            | Error::NoMusicFolder => StatusCode::CONFLICT,
            Error::PlayerGone | Error::PlayerRefused => StatusCode::BAD_GATEWAY,
            Error::Stopping => StatusCode::SERVICE_UNAVAILABLE,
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
        let refusal = Extension(Refusal(error.clone()));
        (code, refusal, Json(ErrorResponse { error })).into_response()
    }
}

/// A handler that takes one needs a login. Take it first, so that nothing else is said to a
/// stranger.
impl FromRequestParts<Arc<App>> for Ctx {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> ApiResult<Self> {
        let ctx = Ctx::from_request(app.clone(), parts).await?;
        ctx.log_who();
        Ok(ctx)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Client {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(parts.extensions.get().cloned().unwrap_or_default())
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
        let PathIds(library, id) = PathIds::from_request_parts(parts, state).await?;
        Ok(Self(library, id))
    }
}

/// Two ids in a path, in order.
pub struct PathIds<A, B>(pub A, pub B);

impl<A: FromStr, B: FromStr, S: Send + Sync> FromRequestParts<S> for PathIds<A, B> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> ApiResult<Self> {
        let path = Path::<(String, String)>::from_request_parts(parts, state).await;
        let ids = path
            .ok()
            .and_then(|Path((a, b))| Some(Self(a.parse().ok()?, b.parse().ok()?)));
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
