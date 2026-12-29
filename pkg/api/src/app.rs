use crate::args::Args;
use crate::attempts::Attempts;
use crate::config::{
    self, LogBufferSize, LogDirEnabled, LogDirMaxFileSize, LogDirMaxFiles, Setting, SettingInfo,
    TrustProxyHeaders,
};
use crate::db::{AppDb, AppReadTxn, AppWriteTxn, LibReadTxn};
use crate::error::Result;
use crate::libraries::Libraries;
use crate::log::LogBuffer;
use crate::log::files::Limits;
use crate::model::{ConfigRow, LibraryId};
use crate::player::Players;
use crate::sonos::Sonos;
use crate::transcode::Transcoder;
use crate::{repo, service};
use anyhow::{Context, bail};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long anything may take to end once the server shuts down. Docker kills it after 10 seconds.
pub const GRACE: Duration = Duration::from_secs(8);

/// What lasts as long as the server does: its command line, its databases, and the players it found.
pub struct App {
    pub args: Args,
    pub libraries: Arc<Libraries>,
    pub players: Players,
    pub transcoder: Transcoder,
    pub logs: LogBuffer,
    pub attempts: Attempts,
    /// The setting `api.trust_proxy_headers`, which every request needs.
    trusts_proxy: AtomicBool,
    /// Cancelled when the server shuts down. Whatever would go on by itself has to end then, within
    /// `GRACE`.
    pub shutdown: CancellationToken,
    app_db: Arc<AppDb>,
}

impl App {
    /// Opens the databases, and creates `amusic.db` the first time.
    pub async fn new(args: Args, logs: LogBuffer) -> anyhow::Result<Arc<Self>> {
        let app_db = Arc::new(AppDb::open(args.app_dir.join("amusic.db")).await?);
        let libraries = Libraries::open(args.app_dir.join("library")).await?;
        let players = Players::new(vec![Box::new(Sonos::new(&args, app_db.clone()))]);
        let shutdown = CancellationToken::new();
        let transcoded = args.app_dir.join("cache/transcode");
        let app = Self {
            players,
            logs,
            attempts: Attempts::default(),
            trusts_proxy: AtomicBool::new(true),
            transcoder: Transcoder::open(transcoded, shutdown.clone())?,
            shutdown,
            args,
            libraries,
            app_db,
        };
        app.save_settings().await?;
        app.log_bad_settings().await?;
        app.apply_settings().await?;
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

    /// A setting, such as `config::SessionExpiry`.
    pub async fn setting<T: Setting>(&self, txn: &AppReadTxn) -> Result<T> {
        config::read(txn).await
    }

    pub fn trusts_proxy(&self) -> bool {
        self.trusts_proxy.load(Ordering::Relaxed)
    }

    /// Does what the settings say about requests and the log, at the start and after a change.
    pub async fn apply_settings(&self) -> Result<()> {
        let txn = self.weird_read_app().await?;
        let TrustProxyHeaders(trusts_proxy) = self.setting(&txn).await?;
        self.trusts_proxy.store(trusts_proxy, Ordering::Relaxed);
        let size: LogBufferSize = self.setting(&txn).await?;
        self.logs.set_max_bytes(size.get());
        let LogDirEnabled(enabled) = self.setting(&txn).await?;
        let limits = Limits {
            max_file_size: self.setting::<LogDirMaxFileSize>(&txn).await?.get(),
            max_files: self.setting::<LogDirMaxFiles>(&txn).await?.get(),
        };
        let dir = self.args.app_dir.join("logs");
        self.logs.set_files(dir, enabled.then_some(limits))?;
        Ok(())
    }

    /// Those from the command line.
    async fn save_settings(&self) -> anyhow::Result<()> {
        if self.args.config.is_empty() {
            return Ok(());
        }
        let txn = self.weird_write_app().await?;
        for (id, value) in self.args.config.clone() {
            let Some(setting) = SettingInfo::find(&id) else {
                bail!("There's no setting called {id}");
            };
            let checked = (setting.check)(&value).map_err(anyhow::Error::msg);
            checked.with_context(|| format!("Failed to set {id}"))?;
            repo::config::weird_save(&ConfigRow { id, value }, &txn).await?;
        }
        Ok(txn.commit().await?)
    }

    /// Follows the players until the server shuts down.
    pub async fn run(&self) {
        self.players.run(&self.shutdown, GRACE).await;
    }

    /// Only once, as the server starts, and not on every request that reads one.
    async fn log_bad_settings(&self) -> Result<()> {
        let txn = self.weird_read_app().await?;
        for row in repo::config::all(&txn).await? {
            let id = &row.id;
            match SettingInfo::find(id).map(|known| (known.check)(&row.value)) {
                Some(Ok(())) => {}
                Some(Err(error)) => {
                    tracing::warn!(id, error, "a setting is invalid, so it has its default");
                }
                None => tracing::warn!(id, "there's no such setting"),
            }
        }
        Ok(())
    }

    /// With no data, and nothing running. The folder goes away with the second value.
    #[cfg(test)]
    pub async fn test() -> (Arc<Self>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let app = Self::new(Args::test(dir.path()), LogBuffer::default());
        (app.await.unwrap(), dir)
    }

    /// Follows these speakers, and has found them.
    #[cfg(test)]
    pub async fn test_with(house: &crate::sonos::fake::House) -> (Arc<Self>, tempfile::TempDir) {
        let (app, dir) = Self::test().await;
        app.test_follow(house).await;
        (app, dir)
    }

    #[cfg(test)]
    pub async fn test_follow(self: &Arc<Self>, house: &crate::sonos::fake::House) {
        let mut ctx = crate::context::Ctx::test(self);
        for (id, value) in [
            (config::SonosDiscovery::ID, serde_json::json!(false)),
            (config::SonosBootstrapHost::ID, house.host().into()),
        ] {
            let value = service::config::SetConfig { value };
            service::config::set(id.into(), value, &mut ctx)
                .await
                .unwrap();
        }
        let running = self.clone();
        tokio::spawn(async move { running.run().await });
        let everyone = house.inside().speakers.len();
        let mut cursor = crate::player::WatchCursor::default();
        while self.players.list().len() < everyone {
            self.players.changes(&mut cursor).await;
        }
    }
}
