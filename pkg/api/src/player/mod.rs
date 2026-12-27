//! Players of music, such as speakers, whoever makes them. `sonos` is the only protocol yet.
//!
//! A player keeps its own queue, and its buttons and other apps can change everything here at any
//! time. So each protocol has a `monitor`, which reports what its players do. `Players` keeps those
//! running, and remembers the last they said, in its `list`. That's the only copy: nothing else asks the
//! players how they are, except a command that has to be sure.

mod list;
mod players;
#[cfg(test)]
mod tests;

use crate::error::{Error, Result};
use async_trait::async_trait;
pub use list::{PlayerChanges, PlayerList, WatchCursor};
pub use players::{MonitorInfo, MonitorState, Players};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{ObjectBuilder, Schema, Type};
use utoipa::{PartialSchema, ToSchema};

/// Which protocol a player speaks, and its id there. Written as `sonos_RINCON_000000000000`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PlayerId {
    /// Without a `_`, since that ends it.
    protocol_id: String,
    /// Only the protocol knows what this means.
    id: String,
}

impl PlayerId {
    pub fn new(protocol_id: &str, id: &str) -> Self {
        Self {
            protocol_id: protocol_id.into(),
            id: id.into(),
        }
    }

    pub fn protocol_id(&self) -> &str {
        &self.protocol_id
    }

    /// Its id there, if it speaks this protocol.
    pub fn of_protocol(&self, protocol_id: &str) -> Option<&str> {
        (self.protocol_id == protocol_id).then_some(&self.id)
    }
}

impl FromStr for PlayerId {
    type Err = &'static str;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        let valid = |c: char| c.is_ascii_alphanumeric() || "_-:.".contains(c);
        match id.split_once('_') {
            Some((protocol_id, own)) if id.chars().all(valid) => Ok(Self::new(protocol_id, own)),
            _ => Err("That isn't the id of a player"),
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
        id.to_string()
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}_{}", self.protocol_id, self.id)
    }
}

impl PartialSchema for PlayerId {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .description(Some("The id of its protocol, a `_`, and its id there"))
            .examples(["sonos_RINCON_000000000000"])
            .into()
    }
}

impl ToSchema for PlayerId {}

/// A player, and all we know of it but its queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub id: PlayerId,
    /// Mostly the room it's in.
    pub name: String,
    pub icon: PlayerIcon,
    pub groupable: Groupable,
    /// The maker's number for it.
    pub serial: Option<String>,
    pub ip: Option<IpAddr>,
    /// Pages that it has about itself.
    pub pages: Vec<PageGroup>,
    /// None if it has none, or hasn't said.
    pub battery: Option<Battery>,
    /// Before anything else, somebody has to `wake` it. Until then, whatever we know of it may be old.
    pub requires_wake: bool,
    /// None if we know nothing.
    pub playback_state: Option<PlaybackState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackState {
    /// It plays what its leader does.
    Follower {
        leader_id: PlayerId,
        /// None until it has said, as with everything here.
        volume: Option<Volume>,
    },
    /// It plays its own, alone or for a group.
    Leader {
        volume: Option<Volume>,
        group_volume: Option<u8>,
        now: Option<NowPlaying>,
    },
}

/// A player as its monitor finds it. The rest comes when it says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPlayer {
    pub id: PlayerId,
    pub name: String,
    pub icon: PlayerIcon,
    pub groupable: Groupable,
    pub serial: Option<String>,
    pub ip: Option<IpAddr>,
    pub pages: Vec<PageGroup>,
    /// If that's how the monitor finds out. Otherwise it says so later.
    pub battery: Option<Battery>,
    pub requires_wake: bool,
    /// The player whose music this one plays, which plays its own. None if this one plays its own.
    pub leader_id: Option<PlayerId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PageGroup {
    pub name: String,
    pub pages: Vec<Page>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Page {
    pub name: String,
    pub url: String,
}

/// Which others a player can play together with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Groupable {
    Never,
    /// Those that speak its protocol, and say this too.
    SameProtocol,
}

const NOT_GROUPABLE: &str = "This player can't be in a group";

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

/// Only portable players have one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct Battery {
    /// From 0 to 100.
    #[schema(maximum = 100)]
    pub percent: u8,
    pub charging: bool,
}

/// What a leader is doing, for its whole group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub transport: TransportState,
    pub source: Source,
    /// What's playing, or would be. None if there's nothing.
    pub current: Option<QueueEntry>,
    /// Where that is in the queue, from 0. None if it isn't from the queue.
    pub index: Option<usize>,
    /// Where it was at `heard_at`.
    pub position_ms: Option<i64>,
    pub heard_at: Instant,
    /// What `control` accepts now.
    pub can: Vec<ActionKind>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    pub entries: Arc<Vec<QueueEntry>>,
    pub state: QueueState,
}

/// What a monitor saw. It may report what hasn't changed: that wakes nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Every player of its protocol that's on the network now. Any other is gone.
    Players(Vec<FoundPlayer>),
    /// Of a leader, as is `GroupVolume` and `Queue`.
    NowPlaying(PlayerId, NowPlaying),
    Volume(PlayerId, Volume),
    GroupVolume(PlayerId, u8),
    Battery(PlayerId, Battery),
    Queue(PlayerId, Queue),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransportState {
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

/// Whether what we have of its queue is what's in there now. If not, we have an older one, or none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QueueState {
    Known,
    /// It changed a moment ago, or we've only found the player.
    #[default]
    Reading,
    /// The player didn't say when asked. There will be another try.
    Unreadable,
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

/// Every player that speaks one protocol.
///
/// Commands return once the player has accepted them. What came of it, the monitor reports.
///
/// What's for a group goes to its leader. If that isn't one any more, it's `Error::NotLeader`, and
/// nothing happens: otherwise there could be music in a room that nobody chose.
#[async_trait]
pub trait PlayerProtocol: Send + Sync {
    /// What the ids of its players begin with. It has no `_`.
    fn protocol_id(&self) -> &'static str;

    /// What people call it.
    fn name(&self) -> &'static str;

    /// Whether to follow its players at all. Asked whenever its monitor would begin, so after changing
    /// this, restart that.
    async fn enabled(&self) -> Result<bool>;

    /// Finds the players, and reports what they do until `stop`. How it finds out is up to it. It
    /// leaves out a player that's no longer on the network.
    ///
    /// Whoever runs this begins it again if it fails, or drops it if it takes too long to stop.
    async fn monitor(&self, events: mpsc::Sender<Event>, stop: CancellationToken) -> Result<()>;

    /// Tries to wake a player that `requires_wake`, and returns at once. The monitor sees whether it worked.
    /// `Players` asks this again until it did.
    async fn wake(&self, _player: &PlayerId) -> Result<()> {
        Ok(())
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

    /// Plays what the leader does, instead of its own. `Players` only asks this if both players are
    /// `groupable`.
    async fn join(&self, _player: &PlayerId, _leader: &PlayerId) -> Result<()> {
        Err(Error::Invalid(NOT_GROUPABLE))
    }

    /// Leaves its group. If it led that, the others go on without it.
    async fn leave(&self, _player: &PlayerId) -> Result<()> {
        Err(Error::Invalid(NOT_GROUPABLE))
    }
}
