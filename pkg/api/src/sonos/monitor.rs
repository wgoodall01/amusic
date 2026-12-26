//! Follows the speakers, by asking them again and again.

use super::{KIND, Sonos, Speaker, discovery};
use crate::config::{self, SonosBootstrapHost};
use crate::error::{Error, Result};
use crate::player::{Event, Player, PlayerId};
use futures_util::future::join_all;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

/// How often to look at everything.
const LOOK: Duration = Duration::from_secs(2);
/// How often to look for speakers that nobody has told us of.
const SEARCH: Duration = Duration::from_secs(600);
/// The same, while there are none.
const SEARCH_EMPTY: Duration = Duration::from_secs(30);
/// One speaker that sleeps shouldn't hold up news of the others.
const PATIENCE: Duration = Duration::from_secs(2);
/// A speaker that hasn't answered for this long isn't on the network any more.
const GONE: Duration = Duration::from_secs(10);

/// How much to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Look {
    Volumes,
    Everything,
}

/// Asks the monitor to look sooner.
#[derive(Default)]
pub struct Poke {
    wanted: Mutex<Option<Look>>,
    notify: Notify,
}

impl Poke {
    /// Once the result is dropped, however the command ended: half of it may have happened.
    pub fn after(&self, look: Look) -> impl Drop {
        struct After<'a>(&'a Poke, Look);
        impl Drop for After<'_> {
            fn drop(&mut self) {
                let mut wanted = self.0.wanted.lock().unwrap_or_else(PoisonError::into_inner);
                *wanted = (*wanted).max(Some(self.1));
                self.0.notify.notify_one();
            }
        }
        After(self, look)
    }

    async fn wait(&self) -> Look {
        loop {
            self.notify.notified().await;
            let mut wanted = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(look) = wanted.take() {
                return look;
            }
        }
    }
}

struct Monitor<'a> {
    sonos: &'a Sonos,
    events: &'a mpsc::Sender<Event>,
    /// Since when each speaker hasn't answered.
    silent: HashMap<String, Instant>,
    /// Which version of its queue each leader last had, and how long that was.
    queues: HashMap<String, (Option<String>, usize)>,
}

pub async fn run(
    sonos: &Sonos,
    events: &mpsc::Sender<Event>,
    stop: &CancellationToken,
) -> Result<()> {
    let mut monitor = Monitor {
        sonos,
        events,
        silent: HashMap::new(),
        queues: HashMap::new(),
    };
    tokio::select! {
        () = stop.cancelled() => Ok(()),
        result = monitor.follow() => result,
    }
}

impl Monitor<'_> {
    /// Only returns if it fails.
    async fn follow(&mut self) -> Result<()> {
        self.search().await?;
        let mut searched = Instant::now();
        let mut answered = Instant::now();
        let mut look = Look::Everything;
        loop {
            let known = self.sonos.known();
            let again = if known.is_empty() {
                SEARCH_EMPTY
            } else {
                SEARCH
            };
            if searched.elapsed() >= again {
                self.search().await?;
                searched = Instant::now();
            }
            if !known.is_empty() {
                match self.look(look).await {
                    Ok(()) => answered = Instant::now(),
                    Err(Error::PlayerGone) if answered.elapsed() < GONE => {}
                    Err(error) => return Err(error),
                }
            }
            look = tokio::select! {
                look = self.sonos.poke.wait() => look,
                () = sleep(LOOK) => Look::Everything,
            };
        }
    }

    async fn search(&self) -> Result<()> {
        let mut ask: Vec<_> = if self.sonos.search {
            discovery::search().await?.into_iter().collect()
        } else {
            Vec::new()
        };
        ask.extend(self.sonos.known());
        let host: SonosBootstrapHost = config::read(&self.sonos.settings.read().await?).await?;
        ask.extend(host.address());
        match self.sonos.house(&ask).await {
            Ok(house) => tracing::info!("found {} Sonos speakers", house.len()),
            // There may be none at all
            Err(Error::PlayerGone) if self.sonos.known().is_empty() => {
                self.send(Event::Players(Vec::new())).await;
            }
            // Whether they're really gone, `look` finds out
            Err(Error::PlayerGone) => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    async fn look(&mut self, look: Look) -> Result<()> {
        let mut house = self.sonos.house(&self.sonos.known()).await?;
        self.silent
            .retain(|id, _| house.iter().any(|speaker| speaker.id == *id));
        self.queues
            .retain(|id, _| house.iter().any(|s| s.id == *id && s.is_leader()));
        let is_gone = |speaker: &Speaker| {
            let since = self.silent.get(&speaker.id);
            since.is_some_and(|since| since.elapsed() >= GONE)
        };
        let live = house.iter().filter(|speaker| !is_gone(speaker));
        self.send(Event::Players(live.map(player).collect())).await;

        let this = &*self;
        let looks = house.iter().map(async |speaker| {
            let seen = timeout(PATIENCE, this.look_at(speaker, look)).await;
            seen.unwrap_or(Err(Error::PlayerGone))
        });
        for (speaker, seen) in house.iter().zip(join_all(looks).await) {
            match seen {
                Ok(queue) => {
                    self.silent.remove(&speaker.id);
                    if let Some(queue) = queue {
                        self.queues.insert(speaker.id.clone(), queue);
                    }
                }
                Err(Error::PlayerGone) => {
                    let id = speaker.id.clone();
                    self.silent.entry(id).or_insert_with(Instant::now);
                }
                // Such as when it joined another group just now
                Err(error) => tracing::debug!(speaker = speaker.name, %error, "can't look"),
            }
        }
        // The next question goes to one that answers
        house.sort_by_key(|speaker| self.silent.contains_key(&speaker.id));
        self.sonos
            .set_known(house.iter().map(|speaker| speaker.address).collect());
        Ok(())
    }

    /// Reports what this speaker does. Returns which queue that was, if it isn't the one we knew.
    async fn look_at(
        &self,
        speaker: &Speaker,
        look: Look,
    ) -> Result<Option<(Option<String>, usize)>> {
        let id = PlayerId::new(KIND, &speaker.id);
        let volume = self.sonos.volume(speaker).await?;
        self.send(Event::Volume(id.clone(), volume)).await;
        if !speaker.is_leader() {
            return Ok(None);
        }
        let volume = self.sonos.group_volume(speaker).await?;
        self.send(Event::GroupVolume(id.clone(), volume)).await;
        if look < Look::Everything {
            return Ok(None);
        }
        let status = self.sonos.status(speaker).await?;
        self.send(Event::Status(id.clone(), status)).await;
        let page = self.sonos.queue_page(speaker, 0, 1).await?;
        let now = (page.version, page.total);
        if self.queues.get(&speaker.id) == Some(&now) {
            return Ok(None);
        }
        let queue = self.sonos.queue(speaker).await?;
        self.send(Event::Queue(id, queue)).await;
        Ok(Some(now))
    }

    async fn send(&self, event: Event) {
        // Whoever listens drops us too when they stop
        let _ = self.events.send(event).await;
    }
}

fn player(speaker: &Speaker) -> Player {
    Player {
        id: PlayerId::new(KIND, &speaker.id),
        name: speaker.name.clone(),
        grouped_to: (!speaker.is_leader()).then(|| PlayerId::new(KIND, &speaker.leader)),
    }
}
