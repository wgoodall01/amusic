//! What every player on the network is doing, the last we heard.

use super::{
    Event, FoundPlayer, NowPlaying, PlaybackState, Player, PlayerId, Queue, TransportState, Volume,
};
use crate::error::{Error, Result};
use crate::watch_lock::Versioned;
use std::collections::HashMap;

/// Players say where they are in whole seconds, and take a moment to say it.
const SLACK_MS: i64 = 2_000;

#[derive(Default)]
pub struct PlayerList {
    players: HashMap<PlayerId, Versioned<Player>>,
    /// Only of leaders. They're not in the players, whose versions would cover them: most of what a player
    /// says has nothing to do with its queue, and that can be long.
    queues: HashMap<PlayerId, Versioned<Queue>>,
}

/// What somebody was last told.
#[derive(Default)]
pub struct WatchCursor {
    /// In the order they were in, with their versions. None if they weren't told anything.
    players: Option<Vec<(PlayerId, u32)>>,
    queues: HashMap<PlayerId, u32>,
}

/// What somebody hasn't been told yet.
#[derive(Default)]
pub struct PlayerChanges {
    /// All the players by name, if there are others than before, or if several changed. That way nobody
    /// sees half of a new group.
    pub list: Option<Vec<Player>>,
    /// The only one that changed.
    pub player: Option<Player>,
    pub queues: Vec<PlayerId>,
}

impl PlayerChanges {
    pub fn is_empty(&self) -> bool {
        self.list.is_none() && self.player.is_none() && self.queues.is_empty()
    }
}

impl WatchCursor {
    /// Everything that isn't as it was the last time. Now it has been told that.
    pub fn diff(&mut self, list: &PlayerList) -> PlayerChanges {
        let mut changes = PlayerChanges::default();
        let players = list.by_name(None);
        let now = players.iter();
        let now = Vec::from_iter(now.map(|player| (player.id.clone(), player.version())));
        let last = self.players.replace(now.clone());
        let same = last.filter(|last| {
            let ids =
                |all: &[(PlayerId, u32)]| Vec::from_iter(all.iter().map(|(id, _)| id.clone()));
            ids(last) == ids(&now)
        });
        match same {
            None => changes.list = Some(list.list(None)),
            Some(last) => {
                let all = players.iter().zip(now.iter().zip(&last));
                let changed = all.filter(|(_, (now, last))| now != last);
                let changed = Vec::from_iter(changed.map(|(player, _)| player));
                match changed[..] {
                    [] => {}
                    [only] => changes.player = Some(Player::clone(only)),
                    _ => changes.list = Some(list.list(None)),
                }
            }
        }
        let queues = list.queues.iter();
        let queues = HashMap::from_iter(queues.map(|(id, queue)| (id.clone(), queue.version())));
        let new = queues
            .iter()
            .filter(|(id, now)| self.queues.get(*id) != Some(*now));
        changes.queues = new.map(|(id, _)| id.clone()).collect();
        self.queues = queues;
        changes
    }
}

impl NowPlaying {
    /// Where it is by now, since it doesn't say so while it only plays on.
    pub fn position_now(&self) -> Option<i64> {
        let position = self.position_ms?;
        if self.transport != TransportState::Playing {
            return Some(position);
        }
        let now = position + self.heard_at.elapsed().as_millis() as i64;
        let end = self.current.as_ref().and_then(|entry| entry.duration_ms);
        Some(end.map_or(now, |end| now.min(end.max(position))))
    }

    /// Whether `next` is only what anybody would expect who knew this.
    fn goes_on(&self, next: &Self) -> bool {
        let near = match (self.position_now(), next.position_ms) {
            (Some(a), Some(b)) => (a - b).abs() <= SLACK_MS,
            (a, b) => a == b,
        };
        let same_but_time = Self {
            position_ms: next.position_ms,
            heard_at: next.heard_at,
            ..self.clone()
        };
        near && same_but_time == *next
    }
}

impl Player {
    /// None if it leads, if only itself, or if we don't know.
    pub fn leader_id(&self) -> Option<&PlayerId> {
        match self.playback_state.as_ref()? {
            PlaybackState::Follower { leader_id, .. } => Some(leader_id),
            PlaybackState::Leader { .. } => None,
        }
    }

    pub fn volume(&self) -> Option<Volume> {
        match self.playback_state.as_ref()? {
            PlaybackState::Follower { volume, .. } | PlaybackState::Leader { volume, .. } => {
                *volume
            }
        }
    }

    /// None if it's in the group of another, or hasn't said.
    pub fn now(&self) -> Option<&NowPlaying> {
        match self.playback_state.as_ref()? {
            PlaybackState::Follower { .. } => None,
            PlaybackState::Leader { now, .. } => now.as_ref(),
        }
    }

    fn leads(&self) -> bool {
        matches!(self.playback_state, Some(PlaybackState::Leader { .. }))
    }
}

impl FoundPlayer {
    /// With what we knew of it already. What it did as a leader is over once it's in the group of another.
    fn known_as(self, before: Option<&Player>) -> Player {
        let volume = before.and_then(Player::volume);
        let state = before.and_then(|before| before.playback_state.as_ref());
        let playback_state = match (self.leader_id, state) {
            // It begins anew once it's awake
            _ if self.requires_wake => None,
            (Some(leader_id), _) => Some(PlaybackState::Follower { leader_id, volume }),
            (None, Some(leader @ PlaybackState::Leader { .. })) => Some(leader.clone()),
            (None, _) => Some(PlaybackState::Leader {
                volume,
                group_volume: None,
                now: None,
            }),
        };
        Player {
            id: self.id,
            name: self.name,
            icon: self.icon,
            groupable: self.groupable,
            serial: self.serial,
            ip: self.ip,
            pages: self.pages,
            battery: self.battery.or(before.and_then(|before| before.battery)),
            requires_wake: self.requires_wake,
            playback_state,
        }
    }
}

impl PlayerList {
    /// Takes in what the monitor of this protocol saw.
    pub fn apply(&mut self, protocol_id: &str, event: Event) {
        match event {
            Event::Players(found) => self.set_players(protocol_id, found),
            Event::NowPlaying(id, next) => self.change(&id, |player| {
                if let Some(PlaybackState::Leader { now, .. }) = &mut player.playback_state
                    && !now.as_ref().is_some_and(|last| last.goes_on(&next))
                {
                    *now = Some(next);
                }
            }),
            Event::Volume(id, new) => self.change(&id, |player| match &mut player.playback_state {
                Some(
                    PlaybackState::Follower { volume, .. } | PlaybackState::Leader { volume, .. },
                ) => *volume = Some(new),
                None => {}
            }),
            Event::GroupVolume(id, new) => self.change(&id, |player| {
                if let Some(PlaybackState::Leader { group_volume, .. }) = &mut player.playback_state
                {
                    *group_volume = Some(new);
                }
            }),
            Event::Battery(id, battery) => {
                self.change(&id, |player| player.battery = Some(battery))
            }
            Event::Queue(id, queue) => {
                if self.players.get(&id).is_some_and(|player| player.leads()) {
                    set(&mut self.queues, id, queue);
                }
            }
        }
    }

    fn change(&mut self, id: &PlayerId, change: impl FnOnce(&mut Player)) {
        // It may have left a moment ago
        if let Some(player) = self.players.get_mut(id) {
            let mut next = (**player).clone();
            change(&mut next);
            player.set(next);
        }
    }

    /// Forgets those of this protocol that weren't found.
    fn set_players(&mut self, protocol_id: &str, all: Vec<FoundPlayer>) {
        self.players.retain(|id, _| {
            id.protocol_id() != protocol_id || all.iter().any(|found| found.id == *id)
        });
        for found in all {
            let id = found.id.clone();
            let before = self.players.get(&id);
            let player = found.known_as(before.map(|before| &**before));
            set(&mut self.players, id, player);
        }
        let players = &self.players;
        self.queues
            .retain(|id, _| players.get(id).is_some_and(|player| player.leads()));
    }

    fn by_name(&self, protocol_id: Option<&str>) -> Vec<&Versioned<Player>> {
        let wanted = |player: &&Versioned<Player>| {
            protocol_id.is_none_or(|wanted| wanted == player.id.protocol_id())
        };
        let mut all = Vec::from_iter(self.players.values().filter(wanted));
        all.sort_by_cached_key(|player| (player.name.to_lowercase(), player.id.to_string()));
        all
    }

    /// By name. Only those of one protocol, if you say which.
    pub fn list(&self, protocol_id: Option<&str>) -> Vec<Player> {
        let all = self.by_name(protocol_id).into_iter();
        all.map(|player| (**player).clone()).collect()
    }

    pub fn player(&self, id: &PlayerId) -> Result<&Player> {
        let player = self.players.get(id).ok_or(Error::NotFound("player"))?;
        Ok(player)
    }

    /// Empty until the player has said.
    pub fn queue(&self, leader: &PlayerId) -> Result<Queue> {
        if self.player(leader)?.leader_id().is_some() {
            return Err(Error::NotLeader);
        }
        let queue = self.queues.get(leader);
        Ok(queue.map(|queue| (**queue).clone()).unwrap_or_default())
    }
}

/// One that wasn't there is new, even if it was there before.
fn set<T: PartialEq>(all: &mut HashMap<PlayerId, Versioned<T>>, id: PlayerId, value: T) {
    match all.get_mut(&id) {
        Some(known) => known.set(value),
        None => {
            all.insert(id, Versioned::new(value));
        }
    }
}
