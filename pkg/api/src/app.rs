use crate::config::{self, Setting, SettingInfo};
use crate::db::{AppDb, AppReadTxn, AppWriteTxn, LibReadTxn};
use crate::env::Env;
use crate::error::Result;
use crate::libraries::Libraries;
use crate::model::LibraryId;
use crate::player::Players;
use crate::sonos::Sonos;
use crate::{repo, service};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long anything may take to end once the server shuts down. Docker kills it after 10 seconds.
pub const GRACE: Duration = Duration::from_secs(8);

/// What lasts as long as the server does: its environment, its databases, and the players it found.
pub struct App {
    pub env: Env,
    pub libraries: Arc<Libraries>,
    pub players: Players,
    /// Cancelled when the server shuts down. Whatever would go on by itself has to end then, within
    /// `GRACE`.
    pub shutdown: CancellationToken,
    app_db: Arc<AppDb>,
}

impl App {
    /// Opens the databases, and creates `amusic.db` the first time.
    pub async fn new(env: Env) -> anyhow::Result<Arc<Self>> {
        let app_db = Arc::new(AppDb::open(env.app_dir.join("amusic.db")).await?);
        let libraries = Libraries::open(env.app_dir.join("library")).await?;
        let players = Players::new(vec![Box::new(Sonos::new(&env, app_db.clone()))]);
        let app = Self {
            players,
            shutdown: CancellationToken::new(),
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

    /// A setting, such as `config::SessionExpiry`.
    pub async fn setting<T: Setting>(&self, txn: &AppReadTxn) -> Result<T> {
        config::read(txn).await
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
        let env = Env::test(dir.path());
        (Self::new(env).await.unwrap(), dir)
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
        let env = Env {
            public_port: listener.local_addr().ok().map(|address| address.port()),
            ..Env::test(dir.path())
        };
        let app = Self::new(env).await.unwrap();
        let server = crate::http_server::build_server(app.clone());
        tokio::spawn(async move { axum::serve(listener, server).await });
        app.test_follow(house).await;
        (app, dir)
    }

    #[cfg(test)]
    async fn test_follow(self: &Arc<Self>, house: &crate::sonos::fake::House) {
        let mut ctx = crate::context::Ctx::test(self);
        let value = serde_json::json!(house.host());
        let host = service::config::SetConfig { value };
        let id = config::SonosBootstrapHost::ID.into();
        service::config::set(id, host, &mut ctx).await.unwrap();
        let running = self.clone();
        tokio::spawn(async move { running.run().await });
        let everyone = house.inside().speakers.len();
        let mut seen = crate::player::Seen::default();
        while self.players.list().len() < everyone {
            self.players.changes(&mut seen).await;
        }
    }
}
