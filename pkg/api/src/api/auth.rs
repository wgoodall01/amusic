//! What the login page needs before anyone has logged in.

use super::session::NewSession;
use super::user::{valid_email, valid_name};
use crate::auth;
use crate::error::{ApiError, ApiResult, Body, ErrorResponse};
use crate::model::{Permission, User, UserId};
use axum::Json;
use axum::extract::State;
use derepo::sqlite::Connection;
use derepo::{Executor, Model, QueryError, save};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Without users, whoever comes first can create one.
pub async fn needs_first_time_setup<'c>(db: impl Executor<'c>) -> Result<bool, QueryError> {
    Ok(User::list().try_first(db).await?.is_none())
}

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
pub async fn metadata(State(db): State<Connection>) -> ApiResult<Json<AuthMetadata>> {
    let needs_first_time_setup = needs_first_time_setup(&db).await?;
    Ok(Json(AuthMetadata {
        needs_first_time_setup,
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FirstTimeSetup {
    pub name: String,
    pub email: String,
    pub password: String,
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
    State(db): State<Connection>,
    Body(body): Body<FirstTimeSetup>,
) -> ApiResult<Json<NewSession>> {
    let done = || ApiError::conflict("There's a user already. Log in instead");
    // Before hashing, which is slow
    if !needs_first_time_setup(&db).await? {
        return Err(done());
    }
    let bcrypt_hash = auth::hash_password(body.password).await?;

    let txn = db.begin().await?;
    if !needs_first_time_setup(&txn).await? {
        return Err(done());
    }
    let user = User {
        id: UserId::new(),
        name: valid_name(&body.name)?,
        email: valid_email(&body.email)?,
    };
    save(&user, &txn).await?;
    Permission::ADMIN.save(&txn, user.id).await?;
    auth::save_password(&txn, user.id, bcrypt_hash).await?;
    let token = auth::create_session(&txn, user.id).await?;
    txn.commit().await?;
    tracing::info!(id = %user.id, "created the first user");
    Ok(Json(NewSession { token }))
}
