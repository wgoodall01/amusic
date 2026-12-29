use super::{
    Event, Groupable, NOT_GROUPABLE, Player, PlayerChanges, PlayerId, PlayerList, PlayerProtocol,
    Queue, WatchCursor,
};
use crate::error::{Error, Result};
use crate::watch_lock::WatchLock;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::join_all;
use serde::Serialize;
use std::panic::AssertUnwindSafe;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use utoipa::ToSchema;

/// How long to wait before a monitor that failed begins again. The last one repeats.
const DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(10),
    Duration::from_secs(60),
];
/// After this long, a monitor works, and the next failure is a new one.
const WORKS: Duration = Duration::from_secs(60);
const NO_PROTOCOL: Error = Error::NotFound("media player");
/// How long a player has to wake up.
const WAKE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });
/// How long to wait before trying to wake it again.
const WAKE_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 2_000 });
/// How many events can wait for us.
const EVENTS: usize = 64;

/// All the players there are, and the monitors that follow them.
pub struct Players {
    protocols: Vec<ProtocolRunner>,
    list: WatchLock<PlayerList>,
}

/// Keeps the monitor of a protocol running.
struct ProtocolRunner {
    protocol: Box<dyn PlayerProtocol>,
    monitor: Mutex<Monitor>,
    restart: Notify,
}

#[derive(Debug, Clone)]
struct Monitor {
    state: MonitorState,
    since: DateTime<Utc>,
    error: Option<String>,
    next_try_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MonitorState {
    Running,
    /// It failed, and begins again soon.
    Waiting,
    /// An admin turned its protocol off.
    Off,
    /// The server is only starting, or shutting down.
    Stopped,
}

/// How the players of a protocol are being followed.
pub struct MonitorInfo {
    pub protocol_id: &'static str,
    pub name: &'static str,
    pub state: MonitorState,
    /// When that began.
    pub since: DateTime<Utc>,
    /// Why it last failed, also if it's running again.
    pub error: Option<String>,
    pub next_try_at: Option<DateTime<Utc>>,
    pub players: Vec<Player>,
}

enum End {
    /// We told it to stop.
    Stopped,
    Restart,
    Failed(String),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Players {
    /// There are no players until `run`.
    pub fn new(protocols: Vec<Box<dyn PlayerProtocol>>) -> Self {
        let runner = |protocol| ProtocolRunner {
            protocol,
            monitor: Mutex::new(Monitor {
                state: MonitorState::Stopped,
                since: Utc::now(),
                error: None,
                next_try_at: None,
            }),
            restart: Notify::new(),
        };
        Self {
            protocols: protocols.into_iter().map(runner).collect(),
            list: WatchLock::new(PlayerList::default()),
        }
    }

    /// Follows every protocol until `shutdown`, and then for at most `grace` more.
    pub async fn run(&self, shutdown: &CancellationToken, grace: Duration) {
        let all = self.protocols.iter();
        let all = all.map(|runner| self.supervise(runner, shutdown, grace));
        join_all(all).await;
    }

    async fn supervise(
        &self,
        runner: &ProtocolRunner,
        shutdown: &CancellationToken,
        grace: Duration,
    ) {
        let name = runner.protocol.name();
        let protocol_id = runner.protocol.protocol_id();
        let mut failures = 0;
        while !shutdown.is_cancelled() {
            let began = Instant::now();
            let end = match runner.protocol.enabled().await {
                Ok(true) => {
                    runner.set(MonitorState::Running, None);
                    let span = tracing::info_span!("media_player", protocol_id);
                    self.follow(runner, shutdown, grace).instrument(span).await
                }
                Ok(false) => {
                    self.turn_off(runner, shutdown).await;
                    End::Restart
                }
                Err(error) => End::Failed(format!("{:#}", anyhow::Error::from(error))),
            };
            let error = match end {
                End::Stopped => break,
                End::Restart => {
                    failures = 0;
                    continue;
                }
                End::Failed(error) => error,
            };
            if began.elapsed() >= WORKS {
                failures = 0;
            }
            let delay = DELAYS[failures.min(DELAYS.len() - 1)];
            failures += 1;
            tracing::error!(
                protocol_id,
                error,
                "the {name} monitor failed. It begins again in {delay:?}"
            );
            if failures >= DELAYS.len() {
                // It isn't only a hiccup, and we'd be showing what nobody knows to be true
                self.apply(runner, Event::Players(Vec::new()));
            }
            lock(&runner.monitor).error = Some(error);
            runner.set(MonitorState::Waiting, Some(Utc::now() + delay));
            tokio::select! {
                () = shutdown.cancelled() => {}
                () = runner.restart.notified() => failures = 0,
                () = sleep(delay) => {}
            }
        }
        runner.set(MonitorState::Stopped, None);
    }

    /// Forgets its players, and waits until it may be on again.
    async fn turn_off(&self, runner: &ProtocolRunner, shutdown: &CancellationToken) {
        lock(&runner.monitor).error = None;
        runner.set(MonitorState::Off, None);
        let protocol_id = runner.protocol.protocol_id();
        tracing::info!(
            protocol_id,
            "player backend {protocol_id} is not enabled, not starting monitor"
        );
        self.apply(runner, Event::Players(Vec::new()));
        tokio::select! {
            () = shutdown.cancelled() => {}
            () = runner.restart.notified() => {}
        }
    }

    /// Runs a monitor once, and takes in what it reports.
    async fn follow(
        &self,
        runner: &ProtocolRunner,
        shutdown: &CancellationToken,
        grace: Duration,
    ) -> End {
        let stop = shutdown.child_token();
        let (sender, mut events) = mpsc::channel(EVENTS);
        let monitor =
            AssertUnwindSafe(runner.protocol.monitor(sender, stop.clone())).catch_unwind();
        tokio::pin!(monitor);
        let mut restart = false;
        let mut stop_by = None;
        let result = loop {
            let too_late = async {
                match stop_by {
                    Some(end) => sleep_until(end).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                Some(event) = events.recv() => self.apply(runner, event),
                result = &mut monitor => break Some(result),
                () = stop.cancelled(), if stop_by.is_none() => stop_by = Some(Instant::now() + grace),
                () = runner.restart.notified(), if !restart => {
                    restart = true;
                    stop.cancel();
                }
                () = too_late => break None,
            }
        };
        while let Ok(event) = events.try_recv() {
            self.apply(runner, event);
        }
        if result.is_none() {
            tracing::warn!("the {} monitor didn't stop in time", runner.protocol.name());
        }
        if shutdown.is_cancelled() {
            return End::Stopped;
        }
        if restart {
            return End::Restart;
        }
        End::Failed(match result {
            Some(Ok(Err(error))) => format!("{:#}", anyhow::Error::from(error)),
            Some(Err(_)) => "it panicked".into(),
            _ => "it stopped by itself".into(),
        })
    }

    fn apply(&self, runner: &ProtocolRunner, event: Event) {
        let protocol_id = runner.protocol.protocol_id();
        self.list.write().apply(protocol_id, event);
    }

    /// Begins every monitor again, now.
    pub fn restart(&self) {
        for runner in &self.protocols {
            runner.restart.notify_one();
        }
    }

    /// It may take a moment until the monitor has caught up with this.
    pub async fn enabled(&self, protocol_id: &str) -> Result<bool> {
        let runner = self.speaking(protocol_id);
        runner.ok_or(NO_PROTOCOL)?.protocol.enabled().await
    }

    pub fn monitors(&self) -> Vec<MonitorInfo> {
        let info = |runner: &ProtocolRunner| {
            let monitor = lock(&runner.monitor).clone();
            MonitorInfo {
                protocol_id: runner.protocol.protocol_id(),
                name: runner.protocol.name(),
                state: monitor.state,
                since: monitor.since,
                error: monitor.error,
                next_try_at: monitor.next_try_at,
                players: self.list.read().list(Some(runner.protocol.protocol_id())),
            }
        };
        self.protocols.iter().map(info).collect()
    }

    /// Who to talk to about a player. It has to be awake.
    pub fn of(&self, id: &PlayerId) -> Result<&dyn PlayerProtocol> {
        let protocol = self.protocol(id)?;
        if self.is_asleep(id).unwrap_or(false) {
            return Err(Error::PlayerAsleep);
        }
        Ok(protocol)
    }

    fn protocol(&self, id: &PlayerId) -> Result<&dyn PlayerProtocol> {
        let runner = self.speaking(id.protocol_id());
        let on = runner.filter(|runner| lock(&runner.monitor).state != MonitorState::Off);
        on.map(|runner| &*runner.protocol)
            .ok_or(Error::NotFound("player"))
    }

    fn is_asleep(&self, id: &PlayerId) -> Result<bool> {
        Ok(self.list.read().player(id)?.requires_wake)
    }

    /// Returns once it's awake.
    pub async fn wake(&self, id: &PlayerId) -> Result<()> {
        let protocol = self.protocol(id)?;
        let mut watcher = self.list.watch();
        let began = Instant::now();
        let awake = async {
            while self.is_asleep(id)? {
                protocol.wake(id).await?;
                let changed = async {
                    while self.is_asleep(id)? {
                        watcher.changed().await;
                    }
                    Ok(())
                };
                if let Ok(end) = timeout(WAKE_AGAIN, changed).await {
                    return end;
                }
            }
            Ok(())
        };
        let end = timeout(WAKE, awake).await.unwrap_or(Err(Error::PlayerGone));
        let took_ms = began.elapsed().as_millis() as u64;
        match &end {
            Ok(()) => tracing::info!(player_id = %id, took_ms, "the player is awake"),
            Err(error) => {
                tracing::warn!(player_id = %id, took_ms, %error, "the player didn't wake up")
            }
        }
        end
    }

    fn speaking(&self, protocol_id: &str) -> Option<&ProtocolRunner> {
        let mut protocols = self.protocols.iter();
        protocols.find(|runner| runner.protocol.protocol_id() == protocol_id)
    }

    /// Makes a player play what the leader does, if the two can.
    pub async fn join(&self, id: &PlayerId, leader: &PlayerId) -> Result<()> {
        for id in [id, leader] {
            let groupable = self.list.read().player(id)?.groupable;
            if groupable == Groupable::Never {
                return Err(Error::Invalid(NOT_GROUPABLE));
            }
        }
        if id.protocol_id() != leader.protocol_id() {
            return Err(Error::Invalid("These players can't be in a group together"));
        }
        self.of(id)?.join(id, leader).await
    }

    /// By name.
    pub fn list(&self) -> Vec<Player> {
        self.list.read().list(None)
    }

    pub fn queue(&self, leader: &PlayerId) -> Result<Queue> {
        self.list.read().queue(leader)
    }

    /// Waits until there's something that `cursor` hasn't been told. The first time, that's everything. If
    /// the caller gives up waiting, nothing is lost.
    pub async fn changes(&self, cursor: &mut WatchCursor) -> PlayerChanges {
        let mut watcher = self.list.watch();
        loop {
            let changes = cursor.diff(&self.list.read());
            if !changes.is_empty() {
                return changes;
            }
            watcher.changed().await;
        }
    }
}

impl ProtocolRunner {
    fn set(&self, state: MonitorState, next_try_at: Option<DateTime<Utc>>) {
        let mut monitor = lock(&self.monitor);
        (monitor.state, monitor.since) = (state, Utc::now());
        monitor.next_try_at = next_try_at;
    }
}
