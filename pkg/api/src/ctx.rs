//! [`Context`]: the config, the database, and the caller's access level, passed to every
//! function that needs any of them. It is a derepo [`Executor`], so `save(&thing, &ctx)`
//! and `Comp::get(id, &ctx)` work directly.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use derepo::sqlite::Connection;
use derepo::{ColumnDef, ColumnMap, DatabaseError, Dialect, Executor, Sql};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::Jwt;
use crate::config::{CONFIG_FILE, Config, ConfigError};
use crate::db::{self, CATALOG_FILE, DbError};

/// What a credential may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// May read everything.
    Read,
    /// May read and change everything.
    ReadWrite,
}

/// A write was attempted with read-only access.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{action}: write access required, but this credential is read-only")]
pub struct ReadOnly {
    /// What was attempted, e.g. "create comp".
    pub action: String,
}

impl Access {
    pub fn can_write(self) -> bool {
        matches!(self, Access::ReadWrite)
    }

    /// Fail unless this access may write. `action` names the attempt for the error message.
    pub fn check_write(self, action: &str) -> Result<(), ReadOnly> {
        if self.can_write() {
            Ok(())
        } else {
            Err(ReadOnly {
                action: action.to_owned(),
            })
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ContextError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("database: {0}")]
    Db(#[from] DbError),
}

/// Everything a request or a job needs. Cheap to clone; clones share the database.
#[derive(Clone)]
pub struct Context {
    pub config: Arc<Config>,
    pub db: Connection,
    /// The caller's access. The server's own context has [`Access::ReadWrite`]; a request's
    /// context carries what its credential allows.
    pub access: Access,
    pub jwt: Arc<Jwt>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("access", &self.access)
            .finish_non_exhaustive()
    }
}

impl Context {
    /// Open an app directory: `config.toml` and `catalog.sqlite3` inside it. The catalog is
    /// created and migrated if needed.
    pub async fn from_app_dir(dir: impl AsRef<Path>) -> Result<Self, ContextError> {
        let dir = dir.as_ref();
        let config = Config::load(dir.join(CONFIG_FILE))?;
        let db = db::open(dir.join(CATALOG_FILE)).await?;
        db::migrate(&db).await?;
        Ok(Self::build(config, db))
    }

    /// A fresh in-memory catalog, for tests.
    pub async fn new_in_memory(config: Config) -> Result<Self, ContextError> {
        let db = db::open_in_memory().await?;
        db::migrate(&db).await?;
        Ok(Self::build(config, db))
    }

    fn build(config: Config, db: Connection) -> Self {
        let jwt = Arc::new(Jwt::from_config(&config));
        Self {
            config: Arc::new(config),
            db,
            access: Access::ReadWrite,
            jwt,
        }
    }

    /// The same context seen with a different access level.
    pub fn with_access(&self, access: Access) -> Self {
        Self {
            access,
            ..self.clone()
        }
    }

    /// Run a closure against the raw SQLite connection on its worker thread. See
    /// [`Connection::call`].
    pub fn call<F, R, E>(&self, f: F) -> impl Future<Output = Result<R, E>> + Send
    where
        F: FnOnce(&mut derepo::sqlite::rusqlite::Connection) -> Result<R, E> + Send + 'static,
        R: Send + 'static,
        E: From<derepo::sqlite::Error> + Send + 'static,
    {
        self.db.call(f)
    }
}

impl<'c> Executor<'c> for &'c Context {
    const DIALECT: Dialect = Dialect::Sqlite;

    fn fetch_all(
        self,
        sql: Sql,
        columns: &'static [ColumnDef],
    ) -> impl Future<Output = Result<Vec<ColumnMap>, DatabaseError>> + Send + 'c {
        (&self.db).fetch_all(sql, columns)
    }

    fn execute(self, sql: Sql) -> impl Future<Output = Result<u64, DatabaseError>> + Send + 'c {
        (&self.db).execute(sql)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_check() {
        assert!(Access::ReadWrite.check_write("x").is_ok());
        let err = Access::Read.check_write("create comp").unwrap_err();
        assert_eq!(
            err.to_string(),
            "create comp: write access required, but this credential is read-only"
        );
    }

    #[tokio::test]
    async fn in_memory_context_is_a_derepo_executor() {
        use crate::model::{Comp, CompId};
        use derepo::Model;
        let ctx = Context::new_in_memory(Config::default()).await.unwrap();
        let comp = Comp {
            id: CompId::new(),
            parent_id: None,
            sort_order: None,
            name: "Work".into(),
            description: None,
        };
        derepo::save(&comp, &ctx).await.unwrap();
        assert_eq!(Comp::get(comp.id, &ctx).await.unwrap(), comp);
        let ro = ctx.with_access(Access::Read);
        assert_eq!(ro.access, Access::Read);
        assert_eq!(Comp::get(comp.id, &ro).await.unwrap().name, "Work");
    }
}
