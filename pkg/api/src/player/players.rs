use super::live::{Changes, Live, Seen, State};
use super::{Event, MediaPlayer, PlayerId, QueueEntry};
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
use utoipa::ToSchema;

/// How long to wait before a monitor that failed begins again. The last one repeats.
const DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(10),
    Duration::from_secs(60),
];
/// After this long, a monitor works, and the next failure is a new one.
const WORKS: Duration = Duration::from_secs(60);
/// How many events can wait for us.
const EVENTS: usize = 64;

/// All the players there are, and the monitors that follow them.
pub struct Players {
    kinds: Vec<Kind>,
    state: Mutex<State>,
    /// Rings whenever something in `state` changed.
    bell: watch::Sender<()>,
}

struct Kind {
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
    /// The server is only starting, or shutting down.
    Stopped,
}

/// How a kind of player is being followed.
pub struct MonitorInfo {
    pub kind: &'static str,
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
    pub fn new(kinds: Vec<Box<dyn MediaPlayer>>) -> Self {
        let kind = |player| Kind {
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
            kinds: kinds.into_iter().map(kind).collect(),
            state: Mutex::new(State::new()),
            bell: watch::Sender::new(()),
        }
    }

    /// Follows every kind of player until `shutdown`, and then for at most `grace` more.
    pub async fn run(&self, shutdown: &CancellationToken, grace: Duration) {
        let all = self.kinds.iter();
        join_all(all.map(|kind| self.supervise(kind, shutdown, grace))).await;
    }

    async fn supervise(&self, kind: &Kind, shutdown: &CancellationToken, grace: Duration) {
        let name = kind.player.name();
        let mut failures = 0;
        while !shutdown.is_cancelled() {
            kind.set(MonitorState::Running, None);
            let began = Instant::now();
            let error = match self.follow(kind, shutdown, grace).await {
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
                error,
                "the {name} monitor failed. It begins again in {delay:?}"
            );
            if failures >= DELAYS.len() {
                // It isn't only a hiccup, and we'd be showing what nobody knows to be true
                self.apply(kind, Event::Players(Vec::new()));
            }
            lock(&kind.monitor).error = Some(error);
            kind.set(MonitorState::Waiting, Some(Utc::now() + delay));
            tokio::select! {
                () = shutdown.cancelled() => {}
                () = kind.restart.notified() => failures = 0,
                () = sleep(delay) => {}
            }
        }
        kind.set(MonitorState::Stopped, None);
    }

    /// Runs a monitor once, and takes in what it reports.
    async fn follow(&self, kind: &Kind, shutdown: &CancellationToken, grace: Duration) -> End {
        let stop = shutdown.child_token();
        let (sender, mut events) = mpsc::channel(EVENTS);
        let monitor = AssertUnwindSafe(kind.player.monitor(sender, stop.clone())).catch_unwind();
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
                Some(event) = events.recv() => self.apply(kind, event),
                result = &mut monitor => break Some(result),
                () = stop.cancelled(), if stop_by.is_none() => stop_by = Some(Instant::now() + grace),
                () = kind.restart.notified(), if !restart => {
                    restart = true;
                    stop.cancel();
                }
                () = too_late => break None,
            }
        };
        while let Ok(event) = events.try_recv() {
            self.apply(kind, event);
        }
        if result.is_none() {
            tracing::warn!("the {} monitor didn't stop in time", kind.player.name());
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

    fn apply(&self, kind: &Kind, event: Event) {
        let changed = lock(&self.state).apply(kind.player.kind(), event);
        if changed {
            self.bell.send_replace(());
        }
    }

    /// Begins every monitor again, now.
    pub fn restart(&self) {
        for kind in &self.kinds {
            kind.restart.notify_one();
        }
    }

    pub fn monitors(&self) -> Vec<MonitorInfo> {
        let info = |kind: &Kind| {
            let monitor = lock(&kind.monitor).clone();
            MonitorInfo {
                kind: kind.player.kind(),
                name: kind.player.name(),
                state: monitor.state,
                since: monitor.since,
                error: monitor.error,
                next_try_at: monitor.next_try_at,
                players: lock(&self.state).list(Some(kind.player.kind())),
            }
        };
        self.kinds.iter().map(info).collect()
    }

    /// For the player that has this kind.
    pub fn callback(&self, kind: &str, token: &str, body: String) -> Result<()> {
        let mut kinds = self.kinds.iter().map(|kind| &kind.player);
        let found = kinds.find(|player| player.kind() == kind);
        found
            .ok_or(Error::NotFound("callback"))?
            .callback(token, body)
    }

    /// Who to talk to about a player.
    pub fn of(&self, id: &PlayerId) -> Result<&dyn MediaPlayer> {
        let mut kinds = self.kinds.iter().map(|kind| kind.player.as_ref());
        let found = kinds.find(|kind| id.of_kind(kind.kind()).is_some());
        found.ok_or(Error::NotFound("player"))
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

impl Kind {
    fn set(&self, state: MonitorState, next_try_at: Option<DateTime<Utc>>) {
        let mut monitor = lock(&self.monitor);
        (monitor.state, monitor.since) = (state, Utc::now());
        monitor.next_try_at = next_try_at;
    }
}
