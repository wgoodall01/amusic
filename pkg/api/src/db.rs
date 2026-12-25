//! `amusic.db`, which holds users, API keys, permissions and settings.
//!
//! SQLite lets any number of transactions read at once, even while one writes. Only one can write at
//! a time. Each needs a connection of its own, so there's one to write with, and a few to read with.

use crate::error::Result;
use anyhow::{Context, anyhow, ensure};
use derepo::sqlite::rusqlite::{self, OpenFlags, TransactionBehavior};
use derepo::sqlite::{self, Connection, Transaction};
use derepo::{ColumnDef, ColumnMap, DatabaseError, Dialect, Executor, Sql};
use std::marker::PhantomData;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// In order. A database's `user_version` says how many of them it has had, so only add to the end.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_iam.sql")];

/// How long to wait for a turn to write.
const WRITE_TIMEOUT: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });

/// How many connections to keep for reading. More are opened when they're all busy, so that a read
/// never waits for another.
const SPARE_READERS: usize = 4;

pub struct AppDb {
    path: PathBuf,
    writer: Connection,
    readers: Arc<Mutex<Vec<Connection>>>,
}

impl AppDb {
    /// Opens the database in a folder, which has to exist. Creates and upgrades the file as needed.
    pub async fn open(app_dir: &Path) -> anyhow::Result<Self> {
        let path = app_dir.join("amusic.db");
        let writer = Connection::open(&path)
            .await
            .with_context(|| format!("Failed to open {}", path.display()))?;
        writer
            .call(migrate)
            .await
            .with_context(|| format!("Failed to upgrade {}", path.display()))?;
        Ok(Self {
            path,
            writer,
            readers: Arc::default(),
        })
    }

    pub async fn read(&self) -> Result<AppReadTxn> {
        let spare = self.readers.lock().unwrap().pop();
        let conn = match spare {
            Some(conn) => conn,
            None => open_reader(self.path.clone()).await?,
        };
        // It would be one that writes, but SQLite makes it read on a connection that's read-only
        let txn = conn.begin().await?;
        let reader = Reader {
            conn: Some(conn),
            readers: self.readers.clone(),
        };
        Ok(AppReadTxn {
            txn,
            _reader: Some(reader),
        })
    }

    pub async fn write<'a>(&self) -> Result<AppWriteTxn<'a>> {
        let txn = tokio::time::timeout(WRITE_TIMEOUT, self.writer.begin()).await;
        let txn = txn.map_err(|_| {
            anyhow!("Waited too long to write to amusic.db. Is one write inside another?")
        })??;
        Ok(AppWriteTxn {
            txn: AppReadTxn { txn, _reader: None },
            _held: Held(PhantomData),
        })
    }
}

async fn open_reader(path: PathBuf) -> Result<Connection, sqlite::Error> {
    Connection::open_with(move || {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = rusqlite::Connection::open_with_flags(path, flags)?;
        conn.execute_batch("PRAGMA temp_store = MEMORY")?;
        Ok(conn)
    })
    .await
}

fn migrate(conn: &mut rusqlite::Connection) -> anyhow::Result<()> {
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

/// A connection on loan. It goes back when it's dropped.
struct Reader {
    conn: Option<Connection>,
    readers: Arc<Mutex<Vec<Connection>>>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut readers = self.readers.lock().unwrap();
        if readers.len() < SPARE_READERS {
            readers.extend(self.conn.take());
        }
    }
}

/// A transaction in `amusic.db` that only reads. It sees the database as it was at its first read.
///
/// It's a type of its own so that it can't be mixed up with one in a library.
pub struct AppReadTxn {
    txn: Transaction,
    _reader: Option<Reader>, // After txn, so that it's over when the connection goes back
}

/// A transaction in `amusic.db` that can also write. Dropping it undoes everything, unless there was
/// a `commit`. It works wherever an `AppReadTxn` does.
///
/// It borrows what it came from until it's dropped, so that there can't be another meanwhile.
pub struct AppWriteTxn<'a> {
    txn: AppReadTxn,
    _held: Held<'a>,
}

struct Held<'a>(PhantomData<&'a mut ()>);

/// Without this, the borrow would end at the transaction's last use, not when it's dropped.
impl Drop for Held<'_> {
    fn drop(&mut self) {}
}

impl AppWriteTxn<'_> {
    pub async fn commit(self) -> Result<()> {
        Ok(self.txn.txn.commit().await?)
    }
}

/// For `call`, which runs plain SQL.
impl Deref for AppReadTxn {
    type Target = Transaction;

    fn deref(&self) -> &Transaction {
        &self.txn
    }
}

impl Deref for AppWriteTxn<'_> {
    type Target = AppReadTxn;

    fn deref(&self) -> &AppReadTxn {
        &self.txn
    }
}

/// For derepo's functions.
macro_rules! executor {
    ($txn:ty) => {
        impl<'c> Executor<'c> for &'c $txn {
            const DIALECT: Dialect = <&Transaction as Executor>::DIALECT;

            fn fetch_all(
                self,
                sql: Sql,
                columns: &'static [ColumnDef],
            ) -> impl Future<Output = Result<Vec<ColumnMap>, DatabaseError>> + Send + 'c {
                let txn: &Transaction = self;
                txn.fetch_all(sql, columns)
            }

            fn execute(
                self,
                sql: Sql,
            ) -> impl Future<Output = Result<u64, DatabaseError>> + Send + 'c {
                let txn: &Transaction = self;
                txn.execute(sql)
            }
        }
    };
}

executor!(AppReadTxn);
executor!(AppWriteTxn<'_>);
