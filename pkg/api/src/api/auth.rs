//! Authentication: the [`Context`] extractor, and the token endpoints.
//!
//! Every handler that takes a `ctx: Context` argument is authenticated: the extractor reads
//! `Authorization: Bearer <token>`, accepts an API key from the config or a JWT from
//! `POST /api/auth/token`, and hands the handler a context whose `access` is what that
//! credential allows.

use axum::extract::{FromRequestParts, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::{Json, http::HeaderMap};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::error::{ApiError, ErrorBody};
use crate::auth::{self, Principal};
use crate::ctx::{Access, Context};

fn bearer(headers: &HeaderMap) -> Result<&str, ApiError> {
    let value = headers.get(AUTHORIZATION).ok_or_else(|| {
        ApiError::Unauthorized(
            "missing Authorization header; send `Authorization: Bearer <api key or token>`".into(),
        )
    })?;
    let value = value
        .to_str()
        .map_err(|_| ApiError::Unauthorized("malformed Authorization header".into()))?;
    value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| {
            ApiError::Unauthorized(
                "Authorization header must be `Bearer <api key or token>`".into(),
            )
        })
}

fn principal(state: &Context, headers: &HeaderMap) -> Result<Principal, ApiError> {
    let token = bearer(headers)?;
    auth::authenticate(&state.config, &state.jwt, token)
        .ok_or_else(|| ApiError::Unauthorized("invalid or expired credential".into()))
}

impl FromRequestParts<Context> for Context {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Context,
    ) -> Result<Self, Self::Rejection> {
        let principal = principal(state, &parts.headers)?;
        Ok(state.with_access(principal.access))
    }
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TokenRequest {
    #[schema(example = "dad")]
    pub username: String,
    #[schema(example = "hunter2")]
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TokenResponse {
    /// Send as `Authorization: Bearer <token>`.
    pub token: String,
    /// Always `Bearer`.
    #[schema(example = "Bearer")]
    pub token_type: String,
    /// When the token stops working (12 hours after issue).
    pub expires_at: DateTime<Utc>,
    /// What the token may do.
    pub access: Access,
}

/// Exchange a username and password for a bearer token.
///
/// The token is a JWT valid for 12 hours. Its access level is re-read from the config on
/// every request, so demoting or removing a user takes effect immediately.
#[utoipa::path(
    post, path = "/auth/token", tag = "auth",
    request_body = TokenRequest,
    responses(
        (status = 200, description = "A token", body = TokenResponse),
        (status = 401, description = "Unknown user or wrong password", body = ErrorBody),
    ),
    security(()),
)]
async fn token(
    State(state): State<Context>,
    Json(req): Json<TokenRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    let principal = auth::login(&state.config, &req.username, &req.password)
        .ok_or_else(|| ApiError::Unauthorized("unknown user or wrong password".into()))?;
    let issued = state
        .jwt
        .issue(&principal.subject, principal.access)
        .map_err(|e| ApiError::Internal(e.into()))?;
    Ok(Json(TokenResponse {
        token: issued.token,
        token_type: "Bearer".into(),
        expires_at: issued.expires_at,
        access: principal.access,
    }))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Whoami {
    /// The username, or `api_key`.
    #[schema(example = "dad")]
    pub subject: String,
    pub access: Access,
}

/// Who the caller is and what they may do. Useful for deciding whether to show edit controls.
#[utoipa::path(
    get, path = "/auth/me", tag = "auth",
    responses(
        (status = 200, body = Whoami),
        (status = 401, description = "No or invalid credential", body = ErrorBody),
    ),
)]
async fn me(State(state): State<Context>, headers: HeaderMap) -> Result<Json<Whoami>, ApiError> {
    let p = principal(&state, &headers)?;
    Ok(Json(Whoami {
        subject: p.subject,
        access: p.access,
    }))
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .routes(routes!(token))
        .routes(routes!(me))
}
