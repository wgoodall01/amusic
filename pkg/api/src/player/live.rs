//! What every player on the network is doing, the last we heard.

use super::{Battery, Event, PlayState, Player, PlayerId, QueueEntry, Status, Volume};
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::time::{Duration, Instant};

/// Players say where they are in whole seconds, and take a moment to say it.
const SLACK_MS: i64 = 2_000;

/// Says that something isn't what it was. It wraps around, so the only question to ask of two is
/// whether they're the same.
type Version = u16;

/// Close to the end, so that every server goes past it soon, and not only one that's been up for
/// weeks.
const FIRST: Version = 65_500;

pub struct State {
    players: HashMap<PlayerId, Entry>,
    /// Of the list: who there is, and how they're grouped.
    version: Version,
    /// Everything counts on from here. With a count each, a player that left and came back could
    /// seem never to have changed.
    last: Version,
}

struct Entry {
    live: Live,
    version: Version,
    queue_version: Version,
}

/// A player, and all we know of it.
#[derive(Debug, Clone)]
pub struct Live {
    pub player: Player,
    /// None until it has said.
    pub volume: Option<Volume>,
    /// None if it has none, or hasn't said.
    pub battery: Option<Battery>,
    /// The rest is only for leaders.
    pub group_volume: Option<u8>,
    status: Option<(Status, Instant)>,
    queue: Option<Arc<Vec<QueueEntry>>>,
}

/// What somebody was last told.
#[derive(Default)]
pub struct Seen {
    list: Option<Version>,
    /// Of the player, and of its queue.
    players: HashMap<PlayerId, (Version, Version)>,
}

/// What somebody hasn't been told yet.
#[derive(Default)]
pub struct Changes {
    /// All the players by name, if there are others than before, or other groups.
    pub list: Option<Vec<Live>>,
    /// Those that changed otherwise.
    pub players: Vec<Live>,
    pub queues: Vec<PlayerId>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.list.is_none() && self.players.is_empty() && self.queues.is_empty()
    }
}

impl Live {
    fn new(player: Player) -> Self {
        Self {
            player,
            volume: None,
            battery: None,
            group_volume: None,
            status: None,
            queue: None,
        }
    }

    /// With the position it has reached by now.
    pub fn status(&self) -> Option<Status> {
        let (status, at) = self.status.as_ref()?;
        let mut status = status.clone();
        status.position_ms = position(&status, at.elapsed());
        Some(status)
    }
}

fn position(status: &Status, since: Duration) -> Option<i64> {
    let position = status.position_ms?;
    if status.state != PlayState::Playing {
        return Some(position);
    }
    let now = position + since.as_millis() as i64;
    let end = status.current.as_ref().and_then(|entry| entry.duration_ms);
    Some(end.map_or(now, |end| now.min(end.max(position))))
}

/// Whether this is only what anybody would expect who knew the last one.
fn goes_on(last: &(Status, Instant), next: &Status) -> bool {
    let (status, at) = last;
    let expected = position(status, at.elapsed());
    let near = match (expected, next.position_ms) {
        (Some(a), Some(b)) => (a - b).abs() <= SLACK_MS,
        (a, b) => a == b,
    };
    let same_but_position = Status {
        position_ms: next.position_ms,
        ..status.clone()
    };
    near && same_but_position == *next
}

impl State {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
            version: FIRST,
            last: FIRST,
        }
    }

    fn next(&mut self) -> Version {
        self.last = self.last.wrapping_add(1);
        self.last
    }

    /// Takes in what the monitor of this protocol saw. False if that was nothing new.
    pub fn apply(&mut self, protocol_id: &str, event: Event) -> bool {
        match event {
            Event::Players(players) => self.set_players(protocol_id, players),
            Event::Status(id, status) => self.change(&id, |live| {
                let last = live.status.as_ref();
                let new = !last.is_some_and(|last| goes_on(last, &status));
                live.status = Some((status, Instant::now()));
                new
            }),
            Event::Volume(id, volume) => {
                self.change(&id, |live| live.volume.replace(volume) != Some(volume))
            }
            Event::Battery(id, battery) => {
                self.change(&id, |live| live.battery.replace(battery) != Some(battery))
            }
            Event::GroupVolume(id, volume) => self.change(&id, |live| {
                live.group_volume.replace(volume) != Some(volume)
            }),
            Event::Queue(id, queue) => {
                let next = self.last.wrapping_add(1);
                let Some(entry) = self.players.get_mut(&id) else {
                    return false;
                };
                let queue = Some(Arc::new(queue));
                if entry.live.queue == queue {
                    return false;
                }
                entry.live.queue = queue;
                (entry.queue_version, self.last) = (next, next);
                true
            }
        }
    }

    /// `change` says whether it did.
    fn change(&mut self, id: &PlayerId, change: impl FnOnce(&mut Live) -> bool) -> bool {
        let next = self.last.wrapping_add(1);
        // It may have left a moment ago
        let Some(entry) = self.players.get_mut(id) else {
            return false;
        };
        if !change(&mut entry.live) {
            return false;
        }
        (entry.version, self.last) = (next, next);
        true
    }

    /// Forgets those of this protocol that aren't in the list.
    fn set_players(&mut self, protocol_id: &str, players: Vec<Player>) -> bool {
        let before = self.players.len();
        self.players.retain(|id, _| {
            id.protocol_id() != protocol_id || players.iter().any(|player| player.id == *id)
        });
        let mut changed = self.players.len() != before;
        for player in players {
            let known = self.players.get(&player.id);
            if known.is_some_and(|entry| entry.live.player == player) {
                continue;
            }
            changed = true;
            let version = self.next();
            let id = player.id.clone();
            let mut live = match self.players.remove(&id) {
                Some(entry) => Live {
                    player,
                    ..entry.live
                },
                None => Live::new(player),
            };
            if live.player.grouped_to.is_some() {
                // What it did as a leader is over
                (live.status, live.queue, live.group_volume) = (None, None, None);
            }
            let entry = Entry {
                live,
                version,
                queue_version: version,
            };
            self.players.insert(id, entry);
        }
        if changed {
            self.version = self.next();
        }
        changed
    }

    /// Everything that isn't as it was when `seen` was last here. Now it has seen that.
    pub fn changes(&self, seen: &mut Seen) -> Changes {
        let mut changes = Changes::default();
        if seen.list != Some(self.version) {
            seen.list = Some(self.version);
            changes.list = Some(self.list(None));
        }
        seen.players.retain(|id, _| self.players.contains_key(id));
        for (id, entry) in &self.players {
            let now = (entry.version, entry.queue_version);
            let last = seen.players.insert(id.clone(), now);
            if changes.list.is_none() && last.map(|last| last.0) != Some(now.0) {
                changes.players.push(entry.live.clone());
            }
            if last.map(|last| last.1) != Some(now.1) {
                changes.queues.push(id.clone());
            }
        }
        changes
    }

    /// By name. Only those of one protocol, if you say which.
    pub fn list(&self, protocol_id: Option<&str>) -> Vec<Live> {
        let wanted = |id: &PlayerId| protocol_id.is_none_or(|wanted| wanted == id.protocol_id());
        let entries = self.players.iter().filter(|(id, _)| wanted(id));
        let mut all: Vec<_> = entries.map(|(_, entry)| entry.live.clone()).collect();
        all.sort_by_cached_key(|live| {
            (live.player.name.to_lowercase(), live.player.id.to_string())
        });
        all
    }

    pub fn player(&self, id: &PlayerId) -> Result<&Player> {
        let entry = self.players.get(id).ok_or(Error::NotFound("player"))?;
        Ok(&entry.live.player)
    }

    /// Empty until the player has said.
    pub fn queue(&self, leader: &PlayerId) -> Result<Arc<Vec<QueueEntry>>> {
        let entry = self.players.get(leader).ok_or(Error::NotFound("player"))?;
        if entry.live.player.grouped_to.is_some() {
            return Err(Error::NotLeader);
        }
        Ok(entry.live.queue.clone().unwrap_or_default())
    }
}
