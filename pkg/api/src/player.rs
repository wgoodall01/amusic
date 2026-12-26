//! Players of music, such as speakers, whoever makes them. `sonos` is the only kind yet.
//!
//! A player keeps its own queue. So its buttons and other apps can change everything here at any
//! time, and we always ask it rather than remember.

use crate::error::{Error, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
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
    /// The player whose music this one plays, which plays its own. None if this one plays its own,
    /// alone or as the leader of a group.
    pub grouped_to: Option<PlayerId>,
    /// From 0 to 100. None if it doesn't answer, like a portable speaker that has gone to sleep.
    pub volume: Option<u8>,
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
    pub group_volume: Option<u8>,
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
/// What's for a group goes to its leader. If that isn't one any more, it's `Error::NotLeader`, and
/// nothing happens: otherwise there could be music in a room that nobody chose.
#[async_trait]
pub trait MediaPlayer: Send + Sync {
    /// What the ids of its players begin with.
    fn kind(&self) -> &'static str;

    /// Looks for players on the network, which takes a few seconds.
    async fn discover(&self) -> Result<()>;

    /// The players found so far, as they are now.
    async fn list(&self) -> Result<Vec<Player>>;

    async fn status(&self, leader: &PlayerId) -> Result<Status>;

    async fn queue(&self, leader: &PlayerId) -> Result<Vec<QueueEntry>>;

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

/// All the players that the server knows of.
pub struct Players {
    kinds: Vec<Box<dyn MediaPlayer>>,
}

impl Players {
    /// Finds none yet, and doesn't touch the network.
    pub fn new(kinds: Vec<Box<dyn MediaPlayer>>) -> Self {
        Self { kinds }
    }

    /// Who to talk to about a player.
    pub fn of(&self, id: &PlayerId) -> Result<&dyn MediaPlayer> {
        let found = self
            .kinds
            .iter()
            .find(|kind| id.of_kind(kind.kind()).is_some());
        found.map(AsRef::as_ref).ok_or(Error::NotFound("player"))
    }

    pub async fn discover(&self) -> Result<()> {
        for kind in &self.kinds {
            kind.discover().await?;
        }
        Ok(())
    }

    /// By name.
    pub async fn list(&self) -> Result<Vec<Player>> {
        let mut all = Vec::new();
        for kind in &self.kinds {
            all.extend(kind.list().await?);
        }
        all.sort_by_cached_key(|player| (player.name.to_lowercase(), player.id.to_string()));
        Ok(all)
    }
}
