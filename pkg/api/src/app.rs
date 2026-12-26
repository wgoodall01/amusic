use crate::config::{Setting, SettingInfo};
use crate::db::{AppDb, AppReadTxn, AppWriteTxn, LibReadTxn};
use crate::env::Env;
use crate::error::Result;
use crate::libraries::Libraries;
use crate::model::LibraryId;
use crate::player::Players;
use crate::sonos::Sonos;
use crate::{repo, service};
use std::sync::Arc;

/// What lasts as long as the server does: its environment, its databases, and the players it found.
pub struct App {
    pub env: Env,
    pub libraries: Arc<Libraries>,
    pub players: Players,
    app_db: AppDb,
}

impl App {
    /// Opens the databases, and creates `amusic.db` the first time.
    pub async fn new(env: Env) -> anyhow::Result<Arc<Self>> {
        let app_db = AppDb::open(env.app_dir.join("amusic.db")).await?;
        let libraries = Libraries::open(env.app_dir.join("library")).await?;
        let players = Players::new(vec![Box::new(Sonos::new(&env)?)]);
        let app = Self {
            players,
            env,
            libraries,
            app_db,
        };
        app.log_bad_settings().await?;
        service::library::find_music(&app).await?;
        Ok(Arc::new(app))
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

    /// Weird: for players, which can't log in. Otherwise use `Ctx::read_library`.
    pub async fn weird_read_library(&self, id: LibraryId) -> Result<LibReadTxn> {
        self.libraries.get(id)?.read().await
    }

    /// A setting, such as `config::SessionExpiry`. It's the default if there's a value that isn't
    /// valid: saving one is impossible, but it may be from an older version, or changed by hand.
    pub async fn setting<T: Setting>(&self, txn: &AppReadTxn) -> Result<T> {
        let row = repo::config::get(T::ID, txn).await?;
        let value = row.and_then(|row| serde_json::from_value(row.value).ok());
        Ok(value.unwrap_or_default())
    }

    /// Only once, as the server starts, and not on every request that reads one.
    async fn log_bad_settings(&self) -> Result<()> {
        let txn = self.weird_read_app().await?;
        for row in repo::config::all(&txn).await? {
            let id = &row.id;
            match SettingInfo::find(id).map(|known| (known.check)(&row.value)) {
                Some(Ok(())) => {}
                Some(Err(error)) => {
                    tracing::error!("The setting {id} is invalid, so it has its default: {error}");
                }
                None => tracing::warn!("There's no setting called {id}"),
            }
        }
        Ok(())
    }

    /// With no data. The folder goes away with the second value.
    #[cfg(test)]
    pub async fn test() -> (Arc<Self>, tempfile::TempDir) {
        Self::test_with(None).await
    }

    /// With a speaker at this address.
    #[cfg(test)]
    pub async fn test_with(sonos_host: Option<String>) -> (Arc<Self>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let env = Env {
            listen: ([127, 0, 0, 1], 0).into(),
            app_dir: dir.path().into(),
            media_dir: dir.path().into(),
            public_port: Some(8080),
            media_url: None,
            sonos_host,
            sonos_discovery: false,
        };
        (Self::new(env).await.unwrap(), dir)
    }
}
