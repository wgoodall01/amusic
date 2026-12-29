use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::{Profile, User, UserId, UserPin, UserState};
use crate::repo::{id, json_ids};
use derepo::sqlite::rusqlite;
use derepo::{Model, save as save_row};
use std::collections::HashMap;

pub async fn save(pin: &UserPin, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(pin, txn).await?)
}

/// How long the PINs of these users are, for those who have chosen. 0 is for no PIN.
pub async fn lengths(
    users: impl IntoIterator<Item = UserId>,
    txn: &AppReadTxn,
    _ctx: &Ctx,
) -> Result<HashMap<String, u32>> {
    let users = json_ids(users);
    let lengths = txn.call(move |conn| {
        let sql = "SELECT user_id, length FROM user_pin
                   WHERE user_id IN (SELECT value FROM json_each(?))";
        let mut query = conn.prepare_cached(sql)?;
        let lengths = query.query_map([users], |row| Ok((row.get(0)?, row.get(1)?)))?;
        lengths.collect::<rusqlite::Result<_>>()
    });
    Ok(lengths.await?)
}

/// The user has to choose again, if they had.
pub async fn delete(user_id: UserId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let sql = "DELETE FROM user_pin WHERE user_id = ?";
    txn.call(move |conn| conn.execute(sql, [user_id.to_string()]))
        .await?;
    Ok(())
}

/// Like `delete`, but only if they chose to have no PIN.
pub async fn delete_if_none(user_id: UserId, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let sql = "DELETE FROM user_pin WHERE user_id = ? AND length = 0";
    txn.call(move |conn| conn.execute(sql, [user_id.to_string()]))
        .await?;
    Ok(())
}

/// Weird: for logging in, which only active users can.
pub async fn find(user_id: UserId, txn: &AppReadTxn) -> Result<Option<UserPin>> {
    match User::try_get(user_id, txn).await? {
        Some(user) if user.state == UserState::Active => Ok(UserPin::try_get(user_id, txn).await?),
        _ => Ok(None),
    }
}

/// Weird: the login page shows these to anyone. They're the active users with a password, since
/// nobody can choose a PIN without one.
pub async fn profiles(txn: &AppReadTxn) -> Result<Vec<Profile>> {
    let profiles = txn.call(|conn| {
        let mut query = conn.prepare_cached(
            "SELECT u.id, u.name, p.length
               FROM user u JOIN user_password w ON w.user_id = u.id
                    LEFT JOIN user_pin p ON p.user_id = u.id
              WHERE u.state = 'active'",
        )?;
        let profiles = query.query_and_then([], |row| {
            anyhow::Ok(Profile {
                user_id: id(row, "id")?,
                name: row.get("name")?,
                pin_length: row.get("length")?,
            })
        })?;
        profiles.collect()
    });
    Ok(profiles.await?)
}
