//! Players of music, such as speakers, whoever makes them. `sonos` is the only kind yet.
//!
//! A player keeps its own queue, and its buttons and other apps can change everything here at any
//! time. So each kind has a `monitor`, which reports what its players do. `Players` keeps those
//! running, and remembers the last they said, in `live`. That's the only copy: nothing else asks the
//! players how they are, except a command that has to be sure.

mod live;
mod players;
#[cfg(test)]
mod tests;

use crate::error::{Error, Result};
use async_trait::async_trait;
pub use live::{Changes, Live, Seen};
pub use players::{MonitorInfo, MonitorState, Players};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use utoipa::ToSchema;

/// The kind of player and its own id, such as `sonos_RINCON_000000000000`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, example = "sonos_RINCON_000000000000")]
pub struct PlayerId(String);

impl PlayerId {
    pub fn new(kind: &str, id: &str) -> Self {
        Self(format!("{kind}_{id}"))
    }

    /// Its own id, if it's of this kind.
    pub fn of_kind(&self, kind: &str) -> Option<&str> {
        self.0.strip_prefix(kind)?.strip_prefix('_')
    }
}

impl FromStr for PlayerId {
    type Err = &'static str;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        let valid = |c: char| c.is_ascii_alphanumeric() || "_-:.".contains(c);
        if id.contains('_') && id.chars().all(valid) {
            Ok(Self(id.into()))
        } else {
            Err("That isn't the id of a player")
        }
    }
}

impl TryFrom<String> for PlayerId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        id.parse()
    }
}

impl From<PlayerId> for String {
    fn from(id: PlayerId) -> Self {
        id.0
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub id: PlayerId,
    /// Mostly the room it's in.
    pub name: String,
    pub icon: PlayerIcon,
    /// The player whose music this one plays, which plays its own. None if this one plays its own,
    /// alone or as the leader of a group.
    pub grouped_to: Option<PlayerId>,
}

/// What it looks like, more or less.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerIcon {
    /// Also for anything that's none of the others.
    #[default]
    Speaker,
    /// Below a TV.
    Soundbar,
    /// With a battery.
    Portable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// From 0 to 100.
    pub level: u8,
    pub muted: bool,
}

/// What a leader is doing, for its whole group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: PlayState,
    pub source: Source,
    /// What's playing, or would be. None if there's nothing.
    pub current: Option<QueueEntry>,
    /// Where that is in the queue, from 0. None if it isn't from the queue.
    pub index: Option<usize>,
    pub position_ms: Option<i64>,
    /// What `control` accepts now.
    pub can: Vec<ActionKind>,
}

/// What a monitor saw. It may report what hasn't changed: that wakes nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Every player of its kind that's on the network now. Any other is gone.
    Players(Vec<Player>),
    /// Of a leader, as is `GroupVolume` and `Queue`.
    Status(PlayerId, Status),
    Volume(PlayerId, Volume),
    GroupVolume(PlayerId, u8),
    Queue(PlayerId, Vec<QueueEntry>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    Playing,
    Paused,
    Stopped,
    /// It's about to play.
    Loading,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Queue,
    Tv,
    /// Something without a queue here, such as radio or AirPlay.
    Other,
    Nothing,
}

/// A file to play. A player knows nothing of libraries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueItem {
    /// On this server, from the `/`. Whoever plays it knows which address the player can reach.
    pub path: String,
    pub mime: &'static str,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<i64>,
}

/// Something that a player has, from us or anyone else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueEntry {
    pub url: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// After what's playing.
    Next,
    /// At the end.
    Last,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    /// Goes to another time in what's playing.
    Seek {
        position_ms: i64,
    },
    /// Plays something else in the queue, counted from 0.
    Jump {
        index: usize,
    },
}

/// An `Action`, without the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek,
    Jump,
}

/// Every player of one kind.
///
/// Commands return once the player has accepted them. What came of it, the monitor reports.
///
/// What's for a group goes to its leader. If that isn't one any more, it's `Error::NotLeader`, and
/// nothing happens: otherwise there could be music in a room that nobody chose.
#[async_trait]
pub trait MediaPlayer: Send + Sync {
    /// What the ids of its players begin with.
    fn kind(&self) -> &'static str;

    /// What people call it.
    fn name(&self) -> &'static str;

    /// Finds the players, and reports what they do until `stop`. How it finds out is up to it. A
    /// player that doesn't answer for about ten seconds is no longer on the network.
    ///
    /// Whoever runs this begins it again if it fails, or drops it if it takes too long to stop.
    async fn monitor(&self, events: mpsc::Sender<Event>, stop: CancellationToken) -> Result<()>;

    /// Takes a request that somebody sent to `/players/callback/{kind}/{token}`. Players can't log in,
    /// so this has to check the token, which only the player should know.
    fn callback(&self, _token: &str, _body: String) -> Result<()> {
        Err(Error::NotFound("callback"))
    }

    /// Replaces the queue, and plays it from `start_at`.
    async fn play(&self, leader: &PlayerId, items: &[QueueItem], start_at: usize) -> Result<()>;

    /// Adds to the queue. If that was empty and nothing plays, this does.
    async fn enqueue(&self, leader: &PlayerId, items: &[QueueItem], place: Place) -> Result<()>;

    async fn control(&self, leader: &PlayerId, action: Action) -> Result<()>;

    /// Changes the volume of every player in the group, and keeps the differences between them.
    async fn set_group_volume(&self, leader: &PlayerId, volume: u8) -> Result<()>;

    async fn set_volume(&self, player: &PlayerId, volume: u8) -> Result<()>;

    async fn set_muted(&self, player: &PlayerId, muted: bool) -> Result<()>;

    /// None if players of this kind can't play together.
    fn grouping(&self) -> Option<&dyn Grouping> {
        None
    }
}

#[async_trait]
pub trait Grouping: Send + Sync {
    /// Plays what the leader does, instead of its own.
    async fn join(&self, player: &PlayerId, leader: &PlayerId) -> Result<()>;

    /// Leaves its group. If it led that, the others go on without it.
    async fn leave(&self, player: &PlayerId) -> Result<()>;
}
