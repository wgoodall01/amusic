//! All the SQL, with a module for each table. A repo only reads and writes: the rules and the
//! permission checks are in `service`, which is all that should call these.
//!
//! Functions take a transaction, and then a `Ctx`. One without a `Ctx` is Weird: it runs before
//! anybody has logged in.

pub mod api_key;
pub mod comp;
pub mod config;
pub mod library;
pub mod password_reset;
pub mod permission;
pub mod rec;
pub mod release;
pub mod session;
pub mod tag;
pub mod tagging;
pub mod track;
pub mod user;
pub mod user_password;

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
