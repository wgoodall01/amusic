//! SQLite databases: `amusic.db`, which holds users, API keys, permissions and settings, and the
//! libraries, which `libraries.rs` manages.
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
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What's in a database. Transactions have it in their type, so that one in `amusic.db` can't be
/// mixed up with one in a library.
pub trait Schema: 'static {
    /// For messages.
    const NAME: &'static str;
    /// In order. A database's `user_version` says how many of them it has had, so only add to the
    /// end.
    const MIGRATIONS: &'static [&'static str];
}

pub enum AppSchema {}

impl Schema for AppSchema {
    const NAME: &'static str = "amusic.db";
    const MIGRATIONS: &'static [&'static str] = &[
        include_str!("../migrations/app/0001_iam.sql"),
        include_str!("../migrations/app/0002_invites.sql"),
        include_str!("../migrations/app/0003_no_triggers.sql"),
        include_str!("../migrations/app/0004_library.sql"),
        include_str!("../migrations/app/0005_user_pin.sql"),
    ];
}

pub enum LibSchema {}

impl Schema for LibSchema {
    const NAME: &'static str = "the library";
    const MIGRATIONS: &'static [&'static str] =
        &[include_str!("../migrations/library/0001_library.sql")];
}

pub type AppDb = Db<AppSchema>;
pub type AppReadTxn = ReadTxn<AppSchema>;
pub type AppWriteTxn<'a> = WriteTxn<'a, AppSchema>;

pub type LibDb = Db<LibSchema>;
pub type LibReadTxn = ReadTxn<LibSchema>;
pub type LibWriteTxn<'a> = WriteTxn<'a, LibSchema>;

/// How long to wait for a turn to write.
const WRITE_TIMEOUT: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });

/// A write that takes longer than this is one to look into.
const LONG: Duration = Duration::from_secs(1);

/// How many connections to keep for reading. More are opened when they're all busy, so that a read
/// never waits for another.
const SPARE_READERS: usize = 4;

pub struct Db<S> {
    path: PathBuf,
    writer: Connection,
    readers: Arc<Mutex<Vec<Connection>>>,
    schema: PhantomData<fn() -> S>,
}

impl<S: Schema> Db<S> {
    /// Opens a database, in a folder that has to exist. Creates and upgrades the file as needed.
    pub async fn open(path: PathBuf) -> anyhow::Result<Self> {
        let writer = Connection::open(&path)
            .await
            .with_context(|| format!("Failed to open {}", path.display()))?;
        writer
            .call(|conn| migrate(conn, S::MIGRATIONS))
            .await
            .with_context(|| format!("Failed to upgrade {}", path.display()))?;
        Ok(Self {
            path,
            writer,
            readers: Arc::default(),
            schema: PhantomData,
        })
    }

    pub async fn read(&self) -> Result<ReadTxn<S>> {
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
        Ok(ReadTxn {
            txn,
            _reader: Some(reader),
            schema: PhantomData,
        })
    }

    pub async fn write<'a>(&self) -> Result<WriteTxn<'a, S>> {
        let began = Instant::now();
        let txn = tokio::time::timeout(WRITE_TIMEOUT, self.writer.begin()).await;
        let waited = began.elapsed();
        let waited_ms = waited.as_millis() as u64;
        if waited > LONG {
            tracing::warn!(
                database = S::NAME,
                waited_ms,
                "waited long for a turn to write"
            );
        } else {
            tracing::trace!(database = S::NAME, waited_ms, "began to write");
        }
        let txn = txn.map_err(|_| {
            anyhow!(
                "Waited too long to write to {}. Is one write inside another?",
                S::NAME
            )
        })??;
        Ok(WriteTxn {
            txn: ReadTxn {
                txn,
                _reader: None,
                schema: PhantomData,
            },
            _held: Held {
                database: S::NAME,
                since: Instant::now(),
                borrowed: PhantomData,
            },
        })
    }

    /// Puts what it can in the file itself, instead of the `-wal` file beside it. It waits for a
    /// write, but not for reads, which can keep some of it from moving.
    pub async fn checkpoint(&self) -> Result<()> {
        let sql = "PRAGMA wal_checkpoint(PASSIVE)";
        let done = self.writer.call(|conn| conn.query_row(sql, [], |_| Ok(())));
        Ok(done.await?)
    }

    /// Without this, it closes some time after it's dropped. The last connection to close leaves
    /// everything in the file itself.
    pub async fn close(self) -> Result<()> {
        Ok(self.writer.close().await?)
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

fn migrate(conn: &mut rusqlite::Connection, migrations: &[&str]) -> anyhow::Result<()> {
    // The container has no folder for temporary files
    conn.execute_batch("PRAGMA temp_store = MEMORY")?;
    let txn = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let done: u32 = txn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let done = done as usize;
    ensure!(
        done <= migrations.len(),
        "It was made by a newer version of amusic"
    );
    for migration in &migrations[done..] {
        txn.execute_batch(migration)?;
    }
    if done < migrations.len() {
        tracing::info!(from = done, to = migrations.len(), "upgraded a database");
    }
    txn.pragma_update(None, "user_version", migrations.len() as u32)?;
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

/// A transaction that only reads. It sees the database as it was at its first read.
pub struct ReadTxn<S> {
    txn: Transaction,
    _reader: Option<Reader>, // After txn, so that it's over when the connection goes back
    schema: PhantomData<fn() -> S>,
}

/// A transaction that can also write. Dropping it undoes everything, unless there was a `commit`.
/// It works wherever a `ReadTxn` does.
///
/// It borrows what it came from until it's dropped, so that there can't be another meanwhile.
pub struct WriteTxn<'a, S> {
    txn: ReadTxn<S>,
    _held: Held<'a>,
}

struct Held<'a> {
    database: &'static str,
    since: Instant,
    borrowed: PhantomData<&'a mut ()>,
}

/// Without this, the borrow would end at the transaction's last use, not when it's dropped.
impl Drop for Held<'_> {
    fn drop(&mut self) {
        let took = self.since.elapsed();
        let (database, took_ms) = (self.database, took.as_millis() as u64);
        if took > LONG {
            // Nobody else could write meanwhile
            tracing::warn!(database, took_ms, "a write took long");
        } else {
            tracing::trace!(database, took_ms, "a write is over");
        }
    }
}

impl<S> WriteTxn<'_, S> {
    pub async fn commit(self) -> Result<()> {
        Ok(self.txn.txn.commit().await?)
    }
}

/// For `call`, which runs plain SQL.
impl<S> Deref for ReadTxn<S> {
    type Target = Transaction;

    fn deref(&self) -> &Transaction {
        &self.txn
    }
}

impl<S> Deref for WriteTxn<'_, S> {
    type Target = ReadTxn<S>;

    fn deref(&self) -> &ReadTxn<S> {
        &self.txn
    }
}

/// For derepo's functions.
macro_rules! executor {
    ($txn:ty) => {
        impl<'c, S: 'static> Executor<'c> for &'c $txn {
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

executor!(ReadTxn<S>);
executor!(WriteTxn<'_, S>);
