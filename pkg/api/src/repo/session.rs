use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{PermissionSet, PrincipalPermission, Session, SessionId, UserId};
use chrono::{DateTime, Utc};
use derepo::{Filter, Model, SqlValue, save as save_row};

pub async fn delete(id: SessionId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let sql = "DELETE FROM session WHERE id = ?";
    txn.call(move |conn| conn.execute(sql, [id.to_string()]))
        .await?;
    Ok(())
}

/// All of a user's, except one if there's one to keep.
pub async fn delete_for_user(
    user_id: UserId,
    keep: Option<SessionId>,
    txn: &AppWriteTxn<'_>,
    _ctx: &Ctx,
) -> Result<()> {
    let params = (user_id.to_string(), keep.map(|id| id.to_string()));
    let sql = "DELETE FROM session WHERE user_id = ? AND id IS NOT ?";
    txn.call(move |conn| conn.execute(sql, params)).await?;
    Ok(())
}

/// Weird: for logging in.
pub async fn create(session: &Session, txn: &AppWriteTxn<'_>) -> Result<()> {
    Ok(save_row(session, txn).await?)
}

/// Weird: for logging in, which cleans up after others.
pub async fn delete_expired(now: DateTime<Utc>, txn: &AppWriteTxn<'_>) -> Result<()> {
    let sql = "DELETE FROM session WHERE expires_at <= ?";
    txn.call(move |conn| conn.execute(sql, [SqlValue::from(now)]))
        .await?;
    Ok(())
}

/// Weird: for authenticating. It may have expired. The permission is its user's.
pub async fn find_by_token(
    token: &str,
    txn: &AppReadTxn,
) -> Result<Option<(Session, PermissionSet)>> {
    #[derive(Filter)]
    #[derepo(for = "Session")]
    struct ByToken {
        token: String,
    }
    let token = token.to_string();
    let session = Session::list()
        .filter(ByToken { token })
        .try_find(txn)
        .await?;
    let Some(session) = session else {
        return Ok(None);
    };
    let user = PrincipalPermission::get(session.user_id.to_string(), txn).await?;
    Ok(Some((session, user.permission)))
}

/// Weird: for authenticating.
pub async fn set_expiry(
    id: SessionId,
    expires_at: DateTime<Utc>,
    txn: &AppWriteTxn<'_>,
) -> Result<()> {
    let params = (SqlValue::from(expires_at), id.to_string());
    let sql = "UPDATE session SET expires_at = ? WHERE id = ?";
    txn.call(move |conn| conn.prepare_cached(sql)?.execute(params))
        .await?;
    Ok(())
}
