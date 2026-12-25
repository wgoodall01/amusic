use crate::auth::{self, Principal};
use crate::error::{ApiError, ApiResult, Body, ErrorResponse};
use crate::model::{Session, User, UserPassword};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use derepo::sqlite::Connection;
use derepo::{Filter, Model};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSession {
    pub email: String,
    pub password: String,
}

/// What logging in gives you.
#[derive(Debug, Serialize, ToSchema)]
pub struct NewSession {
    /// Send this as `Authorization: Bearer`.
    pub token: String,
}

#[derive(Filter)]
#[derepo(for = "User")]
struct ByEmail {
    email: String,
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
pub async fn create(
    State(db): State<Connection>,
    Body(body): Body<CreateSession>,
) -> ApiResult<Json<NewSession>> {
    let wrong = || ApiError::unauthorized("The email or password is wrong");
    let user = User::list().filter(ByEmail {
        email: body.email.trim().to_string(),
    });
    let password = match user.try_find(&db).await? {
        Some(user) => UserPassword::try_get(user.id, &db).await?,
        None => None,
    };
    let hash = password.as_ref().map(|p| p.bcrypt_hash.clone());
    let ok = auth::verify_password(body.password, hash).await?;
    let password = password.filter(|_| ok).ok_or_else(wrong)?;

    let txn = db.begin().await?;
    // Checking took a while: the password may have changed, or the user may be gone
    let now = UserPassword::try_get(password.user_id, &txn).await?;
    if now.is_none_or(|now| now.bcrypt_hash != password.bcrypt_hash) {
        return Err(wrong());
    }
    let token = auth::create_session(&txn, password.user_id).await?;
    txn.commit().await?;
    Ok(Json(NewSession { token }))
}

/// Logs out
#[utoipa::path(
    delete,
    path = "/session",
    tag = "Login",
    operation_id = "deleteSession",
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn delete(State(db): State<Connection>, principal: Principal) -> ApiResult<StatusCode> {
    let (_, session_id) = principal.require_session()?;
    if let Some(session) = Session::try_get(session_id, &db).await? {
        derepo::delete(&session, &db).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
