use crate::context::{Client, Ctx};
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{PermissionSet, PrincipalPermission, Session, SessionId, User, UserId};
use chrono::{DateTime, Utc};
use derepo::{Filter, Model, SqlValue, save as save_row};

/// All of a user's. Some may have expired.
pub async fn for_user(user_id: UserId, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Vec<Session>> {
    #[derive(Filter)]
    #[derepo(for = "Session")]
    struct Of {
        user_id: UserId,
    }
    let list = Session::list().filter(Of { user_id }).page_size(1000);
    Ok(list.execute(txn).await?.records)
}

/// Returns whether the user had it.
pub async fn delete(
    user_id: UserId,
    id: SessionId,
    txn: &AppWriteTxn<'_>,
    _ctx: &Ctx,
) -> Result<bool> {
    let params = (user_id.to_string(), id.to_string());
    let sql = "DELETE FROM session WHERE user_id = ? AND id = ?";
    let deleted = txn.call(move |conn| conn.execute(sql, params)).await?;
    Ok(deleted > 0)
}

pub async fn delete_for_user(user_id: UserId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let sql = "DELETE FROM session WHERE user_id = ?";
    txn.call(move |conn| conn.execute(sql, [user_id.to_string()]))
        .await?;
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

/// Weird: for authenticating. It may have expired, and its user may be disabled. The permission is
/// the user's.
pub async fn find_by_token(
    token: &str,
    txn: &AppReadTxn,
) -> Result<Option<(Session, User, PermissionSet)>> {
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
    let user = User::get(session.user_id, txn).await?;
    let principal = PrincipalPermission::get(session.user_id.to_string(), txn).await?;
    Ok(Some((session, user, principal.permission)))
}

/// Weird: for authenticating.
pub async fn set_last_use(
    id: SessionId,
    last_used_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    client: Client,
    txn: &AppWriteTxn<'_>,
) -> Result<()> {
    let params = (
        SqlValue::from(last_used_at),
        SqlValue::from(expires_at),
        client.ip,
        client.user_agent,
        id.to_string(),
    );
    let sql = "UPDATE session SET last_used_at = ?, expires_at = ?, ip = ?, user_agent = ?
               WHERE id = ?";
    txn.call(move |conn| conn.prepare_cached(sql)?.execute(params))
        .await?;
    Ok(())
}
