use crate::config::Config;
use crate::db::{self, AppTxn};
use crate::error::Result;
use crate::repo;
use anyhow::Context;
use derepo::sqlite::Connection;
use serde::de::DeserializeOwned;
use std::sync::Arc;

/// What lasts as long as the server does: its configuration and its databases.
pub struct App {
    pub config: Config,
    app_db: Connection,
}

impl App {
    /// Opens the database, and creates it the first time.
    pub async fn new(config: Config) -> anyhow::Result<Arc<Self>> {
        let app_db = db::open(&config.app_dir).await?;
        Ok(Arc::new(Self { config, app_db }))
    }

    /// Begins a transaction in `amusic.db`, which is the only way to use it. Dropping it undoes
    /// everything, unless there was a `commit`.
    ///
    /// They take turns, so don't begin one while holding another, or while doing something slow:
    /// the first would wait forever, and the second keeps everybody waiting.
    pub async fn txn_app(&self) -> Result<AppTxn> {
        Ok(AppTxn::new(self.app_db.begin().await?))
    }

    /// A setting from the `config` table, such as `session.expiry_ms`. None if it isn't set.
    pub async fn setting<T: DeserializeOwned>(&self, id: &str, txn: &AppTxn) -> Result<Option<T>> {
        let Some(setting) = repo::config::get(id, txn).await? else {
            return Ok(None);
        };
        let value = serde_json::from_value(setting.value);
        Ok(value.with_context(|| format!("The setting {id} is invalid"))?)
    }

    /// With no data. The folder goes away with the second value.
    #[cfg(test)]
    pub async fn test() -> (Arc<Self>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            listen: ([127, 0, 0, 1], 0).into(),
            app_dir: dir.path().into(),
            media_dir: dir.path().into(),
        };
        (Self::new(config).await.unwrap(), dir)
    }
}
