//! Logging in and out. Most of these are for people who haven't logged in yet.

use super::error::{ApiResult, Body, ErrorResponse};
use crate::app::App;
use crate::context::Ctx;
use crate::service::session::{self, CreateSession, NewSession};
use crate::service::user::{self, FirstTimeSetup};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Serialize;
use std::sync::Arc;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthMetadata {
    /// Whether there are no users yet, so that it's time for the first-time setup.
    pub needs_first_time_setup: bool,
}

/// What the login page should show
#[utoipa::path(
    get,
    path = "/metadata",
    tag = "Login",
    operation_id = "getAuthMetadata",
    security(()),
    responses((status = 200, body = AuthMetadata), (status = "default", body = ErrorResponse))
)]
pub async fn metadata(State(app): State<Arc<App>>) -> ApiResult<Json<AuthMetadata>> {
    let needs_first_time_setup = user::needs_first_time_setup(&app).await?;
    Ok(Json(AuthMetadata {
        needs_first_time_setup,
    }))
}

/// Creates the first user, an admin, and logs them in
///
/// Only works while there are no users.
#[utoipa::path(
    post,
    path = "/first_time_setup",
    tag = "Login",
    operation_id = "firstTimeSetup",
    security(()),
    request_body = FirstTimeSetup,
    responses((status = 200, body = NewSession), (status = "default", body = ErrorResponse))
)]
pub async fn first_time_setup(
    State(app): State<Arc<App>>,
    Body(body): Body<FirstTimeSetup>,
) -> ApiResult<Json<NewSession>> {
    Ok(Json(user::first_time_setup(body, &app).await?))
}

/// Logs in
#[utoipa::path(
    post,
    path = "/session",
    tag = "Login",
    operation_id = "createSession",
    security(()),
    request_body = CreateSession,
    responses((status = 200, body = NewSession), (status = "default", body = ErrorResponse))
)]
pub async fn log_in(
    State(app): State<Arc<App>>,
    Body(body): Body<CreateSession>,
) -> ApiResult<Json<NewSession>> {
    Ok(Json(session::log_in(body, &app).await?))
}

/// Logs out
#[utoipa::path(
    delete,
    path = "/session",
    tag = "Login",
    operation_id = "deleteSession",
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn log_out(mut ctx: Ctx) -> ApiResult<StatusCode> {
    session::log_out(&mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
