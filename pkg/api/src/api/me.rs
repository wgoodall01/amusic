use crate::auth::{self, Identity, Principal};
use crate::error::{ApiError, ApiResult, Body, ErrorResponse};
use crate::model::{Permission, UserPassword};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use derepo::Model;
use derepo::sqlite::Connection;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Who is asking.
#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub kind: PrincipalKind,
    pub id: String,
    pub name: String,
    /// Everything they may do, counting what admin implies and the limits of an API key's owner.
    pub permission: Permission,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    User,
    ApiKey,
}

/// Who you are, and what you may do
#[utoipa::path(
    get,
    path = "/me",
    tag = "Login",
    operation_id = "getMe",
    responses((status = 200, body = Me), (status = "default", body = ErrorResponse))
)]
pub async fn get(principal: Principal) -> Json<Me> {
    let (kind, id, name) = match principal.identity {
        Identity::User { user, .. } => (PrincipalKind::User, user.id.to_string(), user.name),
        Identity::ApiKey { id, name } => (PrincipalKind::ApiKey, id.to_string(), name),
    };
    Json(Me {
        kind,
        id,
        name,
        permission: principal.permission,
    })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMyPassword {
    pub current_password: String,
    pub new_password: String,
}

/// Changes your password, and logs you out everywhere else
#[utoipa::path(
    post,
    path = "/me/password",
    tag = "Login",
    operation_id = "setMyPassword",
    request_body = SetMyPassword,
    responses((status = 204), (status = "default", body = ErrorResponse))
)]
pub async fn set_password(
    State(db): State<Connection>,
    principal: Principal,
    Body(body): Body<SetMyPassword>,
) -> ApiResult<StatusCode> {
    let (user, session_id) = principal.require_session()?;
    let password = UserPassword::try_get(user.id, &db).await?;
    let hash = password.map(|p| p.bcrypt_hash);
    if !auth::verify_password(body.current_password, hash).await? {
        return Err(ApiError::forbidden("The current password is wrong"));
    }
    let bcrypt_hash = auth::hash_password(body.new_password).await?;

    let txn = db.begin().await?;
    auth::save_password(&txn, user.id, bcrypt_hash).await?;
    auth::delete_sessions(&txn, user.id, Some(session_id)).await?;
    txn.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
