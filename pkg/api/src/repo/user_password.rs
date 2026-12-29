use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{User, UserId, UserPassword, UserState};
use crate::repo::json_ids;
use derepo::sqlite::rusqlite;
use derepo::{Filter, Model, save as save_row};
use std::collections::HashSet;

/// None if the user can't log in with a password.
pub async fn get(user_id: UserId, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Option<UserPassword>> {
    Ok(UserPassword::try_get(user_id, txn).await?)
}

pub async fn save(password: &UserPassword, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(password, txn).await?)
}

/// The user can't log in with a password any more, if they could.
pub async fn delete(user_id: UserId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let sql = "DELETE FROM user_password WHERE user_id = ?";
    txn.call(move |conn| conn.execute(sql, [user_id.to_string()]))
        .await?;
    Ok(())
}

/// Which of these users have one.
pub async fn which_have(
    users: impl IntoIterator<Item = UserId>,
    txn: &AppReadTxn,
    _ctx: &Ctx,
) -> Result<HashSet<String>> {
    let users = json_ids(users);
    let have = txn.call(move |conn| {
        let sql = "SELECT user_id FROM user_password
                   WHERE user_id IN (SELECT value FROM json_each(?))";
        let mut query = conn.prepare_cached(sql)?;
        let ids = query.query_map([users], |row| row.get(0))?;
        ids.collect::<rusqlite::Result<_>>()
    });
    Ok(have.await?)
}

/// Weird: for logging in, which only active users can.
pub async fn find(user_id: UserId, txn: &AppReadTxn) -> Result<Option<UserPassword>> {
    match User::try_get(user_id, txn).await? {
        Some(user) if user.state == UserState::Active => {
            Ok(UserPassword::try_get(user_id, txn).await?)
        }
        _ => Ok(None),
    }
}

/// Weird: like `find`.
pub async fn find_by_email(email: &str, txn: &AppReadTxn) -> Result<Option<UserPassword>> {
    #[derive(Filter)]
    #[derepo(for = "User")]
    struct ByEmail {
        email: String,
    }
    let email = email.to_string();
    let user = User::list().filter(ByEmail { email }).try_find(txn).await?;
    match user {
        Some(user) if user.state == UserState::Active => {
            Ok(UserPassword::try_get(user.id, txn).await?)
        }
        _ => Ok(None),
    }
}
