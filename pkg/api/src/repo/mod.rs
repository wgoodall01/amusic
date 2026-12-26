//! All the SQL, with a module for each table. The permission checks and most rules are in `service`,
//! which is all that should call these.
//!
//! What has to be true of the data itself, and is too much for a `CHECK`, is in a function called
//! `validate`. Whatever creates or changes a row calls it first. There are no triggers.
//!
//! Functions take a transaction, and then a `Ctx`. One without a `Ctx` is Weird: it runs before
//! anybody has logged in.

/// For a `WITH RECURSIVE`: `related` has the work `?1`, all its parts, and all that it's part of.
macro_rules! related_works {
    () => {
        "up(id) AS (SELECT ?1 UNION SELECT c.parent_id FROM up JOIN work c ON c.id = up.id
                     WHERE c.parent_id IS NOT NULL),
         down(id) AS (SELECT ?1 UNION SELECT c.id FROM down JOIN work c ON c.parent_id = down.id),
         related(id) AS (SELECT id FROM up UNION SELECT id FROM down) "
    };
}

pub mod api_key;
pub mod attr;
pub mod config;
pub mod library;
pub mod password_reset;
pub mod permission;
pub mod rec;
pub mod release;
pub mod server_library;
pub mod session;
pub mod tag;
pub mod tagging;
pub mod track;
pub mod user;
pub mod user_password;
pub mod work;

use derepo::sqlite::rusqlite::Row;
use std::str::FromStr;

/// An id, from a row of plain SQL.
fn id<T: FromStr>(row: &Row, column: &str) -> anyhow::Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    Ok(row.get::<_, String>(column)?.parse()?)
}

/// For `json_each`, which is how SQLite takes a list.
fn json_ids(ids: impl IntoIterator<Item: ToString>) -> String {
    let ids: Vec<_> = ids.into_iter().map(|id| id.to_string()).collect();
    serde_json::json!(ids).to_string()
}
