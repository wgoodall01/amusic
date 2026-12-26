use crate::args::Args;
use crate::config::{self, DefaultMediaDir, Setting, SettingInfo};
use crate::db::{AppDb, AppReadTxn, AppWriteTxn, LibReadTxn};
use crate::error::Result;
use crate::libraries::Libraries;
use crate::model::{ConfigRow, LibraryId};
use crate::player::Players;
use crate::sonos::Sonos;
use crate::{repo, service};
use anyhow::{Context, bail};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long anything may take to end once the server shuts down. Docker kills it after 10 seconds.
pub const GRACE: Duration = Duration::from_secs(8);

/// What lasts as long as the server does: its command line, its databases, and the players it found.
pub struct App {
    pub args: Args,
    pub libraries: Arc<Libraries>,
    pub players: Players,
    /// Cancelled when the server shuts down. Whatever would go on by itself has to end then, within
    /// `GRACE`.
    pub shutdown: CancellationToken,
    app_db: Arc<AppDb>,
}

impl App {
    /// Opens the databases, and creates `amusic.db` the first time.
    pub async fn new(args: Args) -> anyhow::Result<Arc<Self>> {
        let app_db = Arc::new(AppDb::open(args.app_dir.join("amusic.db")).await?);
        let libraries = Libraries::open(args.app_dir.join("library")).await?;
        let players = Players::new(vec![Box::new(Sonos::new(&args, app_db.clone()))]);
        let app = Self {
            players,
            shutdown: CancellationToken::new(),
            args,
            libraries,
            app_db,
        };
        app.save_settings().await?;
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

    /// A setting, such as `config::SessionExpiry`.
    pub async fn setting<T: Setting>(&self, txn: &AppReadTxn) -> Result<T> {
        config::read(txn).await
    }

    /// Where the music of a new library probably is.
    pub async fn default_media_dir(&self) -> Result<PathBuf> {
        let set: DefaultMediaDir = self.setting(&self.weird_read_app().await?).await?;
        Ok(match set.get() {
            Some(folder) => folder.into(),
            None => std::path::absolute(&self.args.app_dir)?.with_file_name("media"),
        })
    }

    /// Those from the command line.
    async fn save_settings(&self) -> anyhow::Result<()> {
        if self.args.set.is_empty() {
            return Ok(());
        }
        let txn = self.weird_write_app().await?;
        for (id, value) in self.args.set.clone() {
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
                    tracing::error!("The setting {id} is invalid, so it has its default: {error}");
                }
                None => tracing::warn!("There's no setting called {id}"),
            }
        }
        Ok(())
    }

    /// With no data, and nothing running. The folder goes away with the second value.
    #[cfg(test)]
    pub async fn test() -> (Arc<Self>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (Self::new(Args::test(dir.path())).await.unwrap(), dir)
    }

    /// Follows these speakers, and has found them. They can't reach it.
    #[cfg(test)]
    pub async fn test_with(house: &crate::sonos::fake::House) -> (Arc<Self>, tempfile::TempDir) {
        let (app, dir) = Self::test().await;
        app.test_follow(house).await;
        (app, dir)
    }

    /// The same, but it listens, so that they can tell it what they do.
    #[cfg(test)]
    pub async fn test_listening(
        house: &crate::sonos::fake::House,
    ) -> (Arc<Self>, tempfile::TempDir) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let args = Args {
            public_port: listener.local_addr().ok().map(|address| address.port()),
            ..Args::test(dir.path())
        };
        let app = Self::new(args).await.unwrap();
        let server = crate::http_server::build_server(app.clone());
        tokio::spawn(async move { axum::serve(listener, server).await });
        app.test_follow(house).await;
        (app, dir)
    }

    #[cfg(test)]
    async fn test_follow(self: &Arc<Self>, house: &crate::sonos::fake::House) {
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
        let mut seen = crate::player::Seen::default();
        while self.players.list().len() < everyone {
            self.players.changes(&mut seen).await;
        }
    }
}
