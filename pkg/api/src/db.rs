//! `amusic.db`, which holds users, API keys, permissions and settings.

use anyhow::{Context, Result, ensure};
use derepo::sqlite::Connection;
use derepo::sqlite::rusqlite::{self, TransactionBehavior};
use rand::distr::{Alphanumeric, SampleString};
use std::path::Path;

/// In order. A database's `user_version` says how many of them it has had, so only add to the end.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_iam.sql")];

/// Opens the database in a folder, which has to exist. Creates and upgrades the file as needed.
pub async fn open(app_dir: &Path) -> Result<Connection> {
    let path = app_dir.join("amusic.db");
    let db = Connection::open(&path)
        .await
        .with_context(|| format!("Failed to open {}", path.display()))?;
    db.call(migrate)
        .await
        .with_context(|| format!("Failed to upgrade {}", path.display()))?;
    Ok(db)
}

fn migrate(conn: &mut rusqlite::Connection) -> Result<()> {
    // The container has no folder for temporary files
    conn.execute_batch("PRAGMA temp_store = MEMORY")?;
    let txn = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let done: u32 = txn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let done = done as usize;
    ensure!(
        done <= MIGRATIONS.len(),
        "It was made by a newer version of amusic"
    );
    for migration in &MIGRATIONS[done..] {
        txn.execute_batch(migration)?;
    }
    txn.pragma_update(None, "user_version", MIGRATIONS.len() as u32)?;
    txn.commit()?;
    Ok(())
}

/// A secret of 40 characters, prefix included.
pub fn new_secret(prefix: &str) -> String {
    let random = Alphanumeric.sample_string(&mut rand::rng(), 40 - prefix.len());
    format!("{prefix}{random}")
}
