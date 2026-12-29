use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{PasswordReset, User, UserId, UserPassword};
use derepo::{Filter, Model, save as save_row};

/// Replaces the one that the user had.
pub async fn save(reset: &PasswordReset, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(reset, txn).await?)
}

/// A user's, if there is one.
pub async fn delete(user_id: UserId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let sql = "DELETE FROM password_reset WHERE user_id = ?";
    txn.call(move |conn| conn.execute(sql, [user_id.to_string()]))
        .await?;
    Ok(())
}

/// Weird: for whoever has the link. It may have expired.
pub async fn find_by_token(token: &str, txn: &AppReadTxn) -> Result<Option<(PasswordReset, User)>> {
    #[derive(Filter)]
    #[derepo(for = "PasswordReset")]
    struct ByToken {
        token: String,
    }
    let token = token.to_string();
    let list = PasswordReset::list().filter(ByToken { token });
    let Some(reset) = list.try_find(txn).await? else {
        return Ok(None);
    };
    let user = User::get(reset.user_id, txn).await?;
    Ok(Some((reset, user)))
}

/// Weird: this gives a user a new password without asking for the old one. Only when `find_by_token`
/// finds a link that's still good, in the same transaction. It can't be used again. Their PIN goes too.
pub async fn complete(
    user: &User,
    password: &UserPassword,
    end_sessions: bool,
    txn: &AppWriteTxn<'_>,
) -> Result<()> {
    save_row(user, txn).await?;
    save_row(password, txn).await?;
    let id = user.id.to_string();
    txn.call(move |conn| {
        conn.execute("DELETE FROM password_reset WHERE user_id = ?", [&id])?;
        conn.execute("DELETE FROM user_pin WHERE user_id = ?", [&id])?;
        if end_sessions {
            conn.execute("DELETE FROM session WHERE user_id = ?", [&id])?;
        }
        anyhow::Ok(())
    })
    .await?;
    Ok(())
}
