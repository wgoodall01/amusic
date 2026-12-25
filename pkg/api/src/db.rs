//! `amusic.db`, which holds users, API keys, permissions and settings.

use anyhow::{Context, Result, ensure};
use derepo::sqlite::rusqlite::{self, TransactionBehavior};
use derepo::sqlite::{self, Connection, Transaction};
use derepo::{ColumnDef, ColumnMap, DatabaseError, Dialect, Executor, Sql};
use std::ops::Deref;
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

/// A transaction in `amusic.db`, from `App::txn_app`. Dropping it undoes everything, unless there
/// was a `commit`. It's a type of its own so that it can't be mixed up with one in a library.
pub struct AppTxn(Transaction);

impl AppTxn {
    pub fn new(txn: Transaction) -> Self {
        Self(txn)
    }

    pub async fn commit(self) -> Result<(), sqlite::Error> {
        self.0.commit().await
    }
}

/// For `call`, which runs plain SQL.
impl Deref for AppTxn {
    type Target = Transaction;

    fn deref(&self) -> &Transaction {
        &self.0
    }
}

/// For derepo's functions.
impl<'c> Executor<'c> for &'c AppTxn {
    const DIALECT: Dialect = <&Transaction as Executor>::DIALECT;

    fn fetch_all(
        self,
        sql: Sql,
        columns: &'static [ColumnDef],
    ) -> impl Future<Output = Result<Vec<ColumnMap>, DatabaseError>> + Send + 'c {
        (&self.0).fetch_all(sql, columns)
    }

    fn execute(self, sql: Sql) -> impl Future<Output = Result<u64, DatabaseError>> + Send + 'c {
        (&self.0).execute(sql)
    }
}
