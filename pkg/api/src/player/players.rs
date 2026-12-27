use super::live::{Changes, Live, Seen, State};
use super::{Event, Groupable, MediaPlayer, NOT_GROUPABLE, PlayerId, QueueEntry};
use crate::error::{Error, Result};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::join_all;
use serde::Serialize;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, sleep, sleep_until};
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
/// How many events can wait for us.
const EVENTS: usize = 64;

/// All the players there are, and the monitors that follow them.
pub struct Players {
    protocols: Vec<Protocol>,
    state: Mutex<State>,
    /// Rings whenever something in `state` changed.
    bell: watch::Sender<()>,
}

struct Protocol {
    player: Box<dyn MediaPlayer>,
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
    pub players: Vec<Live>,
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
    pub fn new(protocols: Vec<Box<dyn MediaPlayer>>) -> Self {
        let protocol = |player| Protocol {
            player,
            monitor: Mutex::new(Monitor {
                state: MonitorState::Stopped,
                since: Utc::now(),
                error: None,
                next_try_at: None,
            }),
            restart: Notify::new(),
        };
        Self {
            protocols: protocols.into_iter().map(protocol).collect(),
            state: Mutex::new(State::new()),
            bell: watch::Sender::new(()),
        }
    }

    /// Follows every protocol until `shutdown`, and then for at most `grace` more.
    pub async fn run(&self, shutdown: &CancellationToken, grace: Duration) {
        let all = self.protocols.iter();
        let all = all.map(|protocol| self.supervise(protocol, shutdown, grace));
        join_all(all).await;
    }

    async fn supervise(&self, protocol: &Protocol, shutdown: &CancellationToken, grace: Duration) {
        let name = protocol.player.name();
        let protocol_id = protocol.player.protocol_id();
        let mut failures = 0;
        while !shutdown.is_cancelled() {
            let began = Instant::now();
            let end = match protocol.player.enabled().await {
                Ok(true) => {
                    protocol.set(MonitorState::Running, None);
                    let span = tracing::info_span!("media_player", protocol_id);
                    self.follow(protocol, shutdown, grace)
                        .instrument(span)
                        .await
                }
                Ok(false) => {
                    self.turn_off(protocol, shutdown).await;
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
                self.apply(protocol, Event::Players(Vec::new()));
            }
            lock(&protocol.monitor).error = Some(error);
            protocol.set(MonitorState::Waiting, Some(Utc::now() + delay));
            tokio::select! {
                () = shutdown.cancelled() => {}
                () = protocol.restart.notified() => failures = 0,
                () = sleep(delay) => {}
            }
        }
        protocol.set(MonitorState::Stopped, None);
    }

    /// Forgets its players, and waits until it may be on again.
    async fn turn_off(&self, protocol: &Protocol, shutdown: &CancellationToken) {
        lock(&protocol.monitor).error = None;
        protocol.set(MonitorState::Off, None);
        let protocol_id = protocol.player.protocol_id();
        tracing::info!(
            protocol_id,
            "player backend {protocol_id} is not enabled, not starting monitor"
        );
        self.apply(protocol, Event::Players(Vec::new()));
        tokio::select! {
            () = shutdown.cancelled() => {}
            () = protocol.restart.notified() => {}
        }
    }

    /// Runs a monitor once, and takes in what it reports.
    async fn follow(
        &self,
        protocol: &Protocol,
        shutdown: &CancellationToken,
        grace: Duration,
    ) -> End {
        let stop = shutdown.child_token();
        let (sender, mut events) = mpsc::channel(EVENTS);
        let monitor =
            AssertUnwindSafe(protocol.player.monitor(sender, stop.clone())).catch_unwind();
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
                Some(event) = events.recv() => self.apply(protocol, event),
                result = &mut monitor => break Some(result),
                () = stop.cancelled(), if stop_by.is_none() => stop_by = Some(Instant::now() + grace),
                () = protocol.restart.notified(), if !restart => {
                    restart = true;
                    stop.cancel();
                }
                () = too_late => break None,
            }
        };
        while let Ok(event) = events.try_recv() {
            self.apply(protocol, event);
        }
        if result.is_none() {
            tracing::warn!("the {} monitor didn't stop in time", protocol.player.name());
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

    fn apply(&self, protocol: &Protocol, event: Event) {
        let changed = lock(&self.state).apply(protocol.player.protocol_id(), event);
        if changed {
            self.bell.send_replace(());
        }
    }

    /// Begins every monitor again, now.
    pub fn restart(&self) {
        for protocol in &self.protocols {
            protocol.restart.notify_one();
        }
    }

    /// It may take a moment until the monitor has caught up with this.
    pub async fn enabled(&self, protocol_id: &str) -> Result<bool> {
        let protocol = self.speaking(protocol_id);
        protocol.ok_or(NO_PROTOCOL)?.player.enabled().await
    }

    pub fn monitors(&self) -> Vec<MonitorInfo> {
        let info = |protocol: &Protocol| {
            let monitor = lock(&protocol.monitor).clone();
            MonitorInfo {
                protocol_id: protocol.player.protocol_id(),
                name: protocol.player.name(),
                state: monitor.state,
                since: monitor.since,
                error: monitor.error,
                next_try_at: monitor.next_try_at,
                players: lock(&self.state).list(Some(protocol.player.protocol_id())),
            }
        };
        self.protocols.iter().map(info).collect()
    }

    /// Who to talk to about a player.
    pub fn of(&self, id: &PlayerId) -> Result<&dyn MediaPlayer> {
        let protocol = self.speaking(id.protocol_id());
        let on = protocol.filter(|protocol| lock(&protocol.monitor).state != MonitorState::Off);
        on.map(|protocol| &*protocol.player)
            .ok_or(Error::NotFound("player"))
    }

    fn speaking(&self, protocol_id: &str) -> Option<&Protocol> {
        let mut protocols = self.protocols.iter();
        protocols.find(|protocol| protocol.player.protocol_id() == protocol_id)
    }

    /// Makes a player play what the leader does, if the two can.
    pub async fn join(&self, id: &PlayerId, leader: &PlayerId) -> Result<()> {
        for id in [id, leader] {
            let groupable = lock(&self.state).player(id)?.groupable;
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
    pub fn list(&self) -> Vec<Live> {
        lock(&self.state).list(None)
    }

    pub fn queue(&self, leader: &PlayerId) -> Result<Arc<Vec<QueueEntry>>> {
        lock(&self.state).queue(leader)
    }

    /// Waits until there's something that `seen` hasn't seen. The first time, that's everything. If
    /// the caller gives up waiting, nothing is lost.
    pub async fn changes(&self, seen: &mut Seen) -> Changes {
        // Before looking, or we'd miss what happens in between
        let mut bell = self.bell.subscribe();
        loop {
            bell.mark_unchanged();
            let changes = lock(&self.state).changes(seen);
            if !changes.is_empty() {
                return changes;
            }
            if bell.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

impl Protocol {
    fn set(&self, state: MonitorState, next_try_at: Option<DateTime<Utc>>) {
        let mut monitor = lock(&self.monitor);
        (monitor.state, monitor.since) = (state, Utc::now());
        monitor.next_try_at = next_try_at;
    }
}
