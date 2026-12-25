use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{User, UserId, UserPassword};
use derepo::{Filter, Model, save as save_row};

/// None if the user can't log in with a password.
pub async fn get(user_id: UserId, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Option<UserPassword>> {
    Ok(UserPassword::try_get(user_id, txn).await?)
}

pub async fn save(password: &UserPassword, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(password, txn).await?)
}

/// Weird: for logging in.
pub async fn find_by_email(email: &str, txn: &AppReadTxn) -> Result<Option<UserPassword>> {
    #[derive(Filter)]
    #[derepo(for = "User")]
    struct ByEmail {
        email: String,
    }
    let email = email.to_string();
    let user = User::list().filter(ByEmail { email }).try_find(txn).await?;
    match user {
        Some(user) => Ok(UserPassword::try_get(user.id, txn).await?),
        None => Ok(None),
    }
}
