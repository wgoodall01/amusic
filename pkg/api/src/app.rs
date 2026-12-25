use crate::config::Config;
use crate::db::{AppDb, AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::libraries::Libraries;
use crate::repo;
use anyhow::Context;
use serde::de::DeserializeOwned;
use std::sync::Arc;

/// What lasts as long as the server does: its configuration and its databases.
pub struct App {
    pub config: Config,
    pub libraries: Arc<Libraries>,
    app_db: AppDb,
}

impl App {
    /// Opens the databases, and creates `amusic.db` the first time.
    pub async fn new(config: Config) -> anyhow::Result<Arc<Self>> {
        let app_db = AppDb::open(config.app_dir.join("amusic.db")).await?;
        let libraries = Libraries::open(config.app_dir.join("library")).await?;
        Ok(Arc::new(Self {
            config,
            libraries,
            app_db,
        }))
    }

    /// Weird: for before anybody has logged in. Otherwise use `Ctx::read_app`.
    pub async fn weird_read_app(&self) -> Result<AppReadTxn> {
        self.app_db.read().await
    }

    /// Weird: for before anybody has logged in. Otherwise use `Ctx::write_app`, which can't be
    /// called while there's another. This can, and then it fails after a few seconds.
    pub async fn weird_write_app(&self) -> Result<AppWriteTxn<'_>> {
        self.app_db.write().await
    }

    /// A setting from the `config` table, such as `session.expiry_ms`. None if it isn't set.
    pub async fn setting<T: DeserializeOwned>(
        &self,
        id: &str,
        txn: &AppReadTxn,
    ) -> Result<Option<T>> {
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
