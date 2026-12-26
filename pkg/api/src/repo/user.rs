use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::{Error, Result};
use crate::model::{PermissionSet, PrincipalPermission, User, UserId, UserPassword};
use crate::page::{PageRef, Paged};
use derepo::sqlite::{self, rusqlite};
use derepo::{DatabaseError, Filter, Model, SaveError, Sql, save as save_row, sql};

/// Part of a name or email.
struct Matches(String);

impl Filter for Matches {
    type Model = User;

    fn to_sql(&self) -> Sql {
        let q = self.0.trim();
        sql!("(instr(lower(name), lower({q})) OR instr(lower(email), lower({q})))")
    }
}

pub async fn search(q: String, page: PageRef, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Paged<User>> {
    page.get(User::list().filter(Matches(q)), txn).await
}

pub async fn get(id: UserId, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Option<User>> {
    Ok(User::try_get(id, txn).await?)
}

/// Those of these that exist.
pub async fn get_many(id: Vec<UserId>, txn: &AppReadTxn, _ctx: &Ctx) -> Result<Vec<User>> {
    #[derive(Filter)]
    #[derepo(for = "User")]
    struct In {
        #[derepo(op = "in")]
        id: Vec<UserId>,
    }
    let count = id.len().max(1);
    let list = User::list().filter(In { id });
    Ok(list.page_size(count).execute(txn).await?.records)
}

/// Creates or changes one.
pub async fn save(user: &User, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    save_row(user, txn).await.map_err(|error| match &error {
        SaveError::Database(DatabaseError::Sqlite(sqlite::Error::Sqlite(
            rusqlite::Error::SqliteFailure(e, _),
        ))) if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE => Error::EmailTaken,
        _ => error.into(),
    })
}

/// Their password, reset link, sessions, API keys and permission go too.
pub async fn delete(user: &User, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    // Their API keys go by themselves, but the permissions of those don't
    let id = user.id.to_string();
    let sql = "DELETE FROM permission
                WHERE principal = ?1 OR principal IN (SELECT id FROM api_key WHERE owner = ?1)";
    txn.call(move |conn| conn.execute(sql, [id])).await?;
    Ok(derepo::delete(user, txn).await?)
}

/// Weird: the login page asks this.
pub async fn any_exist(txn: &AppReadTxn) -> Result<bool> {
    Ok(User::list().try_first(txn).await?.is_some())
}

/// Weird: this makes an admin for whoever asks. Only when `any_exist` says no, in the same
/// transaction.
pub async fn create_first_admin(
    user: &User,
    password: &UserPassword,
    txn: &AppWriteTxn<'_>,
) -> Result<()> {
    let permission = PrincipalPermission {
        principal: user.id.to_string(),
        permission: PermissionSet::ADMIN,
    };
    save_row(user, txn).await?;
    save_row(&permission, txn).await?;
    save_row(password, txn).await?;
    Ok(())
}
