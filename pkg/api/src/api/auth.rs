//! Logging in and out. Most of these are for people who haven't logged in yet.

use super::error::{ApiResult, Body, ErrorResponse, Params};
use crate::app::App;
use crate::context::{Client, Ctx};
use crate::service::password_reset::{self, CompletePasswordReset, PasswordResetInfo};
use crate::service::session::{
    self, AuthMetadata, CreateProfileSession, CreateSession, NewSession,
};
use crate::service::user::{self, FirstTimeSetup};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use std::sync::Arc;
use utoipa::IntoParams;

/// What the login page should show
#[utoipa::path(
    get,
    path = "/metadata",
    tag = "Login",
    operation_id = "auth_metadata_get",
    security(()),
    responses((status = 200, body = AuthMetadata), (status = "default", body = ErrorResponse))
)]
pub async fn metadata(State(app): State<Arc<App>>) -> ApiResult<Json<AuthMetadata>> {
    Ok(Json(session::metadata(&app).await?))
}

/// Creates the first user, an admin, and logs them in
///
/// Only works while there are no users.
#[utoipa::path(
    post,
    path = "/first_time_setup",
    tag = "Login",
    operation_id = "auth_first_time_setup",
    security(()),
    request_body = FirstTimeSetup,
    responses((status = 200, body = NewSession), (status = "default", body = ErrorResponse))
)]
pub async fn first_time_setup(
    State(app): State<Arc<App>>,
    client: Client,
    Body(body): Body<FirstTimeSetup>,
) -> ApiResult<Json<NewSession>> {
    Ok(Json(user::first_time_setup(body, client, &app).await?))
}

/// Logs in
#[utoipa::path(
    post,
    path = "/session",
    tag = "Login",
    operation_id = "auth_session_create",
    security(()),
    request_body = CreateSession,
    responses((status = 200, body = NewSession), (status = "default", body = ErrorResponse))
)]
pub async fn log_in(
    State(app): State<Arc<App>>,
    client: Client,
    Body(body): Body<CreateSession>,
) -> ApiResult<Json<NewSession>> {
    Ok(Json(session::log_in(body, client, &app).await?))
}

/// Logs in from the home screen
///
/// Only works while the setting `auth.login_screen` is `home`.
#[utoipa::path(
    post,
    path = "/profile_session",
    tag = "Login",
    operation_id = "auth_profile_session_create",
    security(()),
    request_body = CreateProfileSession,
    responses((status = 200, body = NewSession), (status = "default", body = ErrorResponse))
)]
pub async fn log_in_as(
    State(app): State<Arc<App>>,
    client: Client,
    Body(body): Body<CreateProfileSession>,
) -> ApiResult<Json<NewSession>> {
    Ok(Json(session::log_in_as(body, client, &app).await?))
}

/// Logs out
#[utoipa::path(
    delete,
    path = "/session",
    tag = "Login",
    operation_id = "auth_session_delete",
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn log_out(mut ctx: Ctx) -> ApiResult<StatusCode> {
    session::log_out(&mut ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ResetCode {
    /// The `code` in the link.
    pub code: String,
}

/// Whom a link to choose a password is for
#[utoipa::path(
    get,
    path = "/password_reset",
    tag = "Login",
    operation_id = "auth_password_reset_get",
    security(()),
    params(ResetCode),
    responses((status = 200, body = PasswordResetInfo), (status = "default", body = ErrorResponse))
)]
pub async fn get_password_reset(
    State(app): State<Arc<App>>,
    Params(reset): Params<ResetCode>,
) -> ApiResult<Json<PasswordResetInfo>> {
    Ok(Json(password_reset::get(&reset.code, &app).await?))
}

/// Chooses a password, with a link
///
/// Works once. Log in with it afterwards.
#[utoipa::path(
    post,
    path = "/password_reset",
    tag = "Login",
    operation_id = "auth_password_reset_complete",
    security(()),
    request_body = CompletePasswordReset,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn complete_password_reset(
    State(app): State<Arc<App>>,
    Body(body): Body<CompletePasswordReset>,
) -> ApiResult<StatusCode> {
    password_reset::complete(body, &app).await?;
    Ok(StatusCode::NO_CONTENT)
}
