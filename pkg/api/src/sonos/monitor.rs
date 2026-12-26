//! Follows the speakers. They say when something changes, if they can reach us. Otherwise, or until they
//! do, we ask them again and again.

use super::soap::{self, Service};
use super::subscription::Subscriptions;
use super::{PROTOCOL_ID, Sonos, Speaker, discovery};
use crate::config::{self, SonosBootstrapHost, SonosDiscovery};
use crate::error::{Error, Result};
use crate::player::{Event, Groupable, Player, PlayerIcon, PlayerId, Volume};
use futures_util::future::join_all;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::sync::CancellationToken;

/// How often to look at everything, if the speakers don't say what they do.
const LOOK: Duration = Duration::from_secs(2);
/// The same if they do, in case we missed something.
const LOOK_ANYWAY: Duration = Duration::from_secs(30);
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

/// Which version of its queue a leader has, and how long that is.
type QueueVersion = (Option<String>, usize);

struct Monitor<'a> {
    sonos: &'a Sonos,
    events: &'a mpsc::Sender<Event>,
    house: Vec<Speaker>,
    /// Since when each speaker hasn't answered.
    silent: HashMap<String, Instant>,
    /// What we last read. For leaders.
    queues: HashMap<String, QueueVersion>,
    /// An event only has what changed: how loud, or whether it's muted.
    volumes: HashMap<String, Volume>,
    /// These never change, so each speaker is only asked once.
    icons: HashMap<String, PlayerIcon>,
}

pub async fn run(
    sonos: &Sonos,
    events: &mpsc::Sender<Event>,
    stop: &CancellationToken,
) -> Result<()> {
    let mut monitor = Monitor {
        sonos,
        events,
        house: Vec::new(),
        silent: HashMap::new(),
        queues: HashMap::new(),
        volumes: HashMap::new(),
        icons: HashMap::new(),
    };
    let mut subscriptions = Subscriptions::new(sonos);
    let result = tokio::select! {
        () = stop.cancelled() => Ok(()),
        result = monitor.follow(&mut subscriptions) => result,
    };
    subscriptions.end_all().await;
    result
}

impl Monitor<'_> {
    /// Only returns if it fails.
    async fn follow(&mut self, subscriptions: &mut Subscriptions<'_>) -> Result<()> {
        self.search().await?;
        let mut searched = Instant::now();
        let mut answered = Instant::now();
        let mut look = Some(Look::Everything);
        let mut looked = Instant::now();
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
            if let Some(look) = look.filter(|_| !known.is_empty()) {
                match self.look(look).await {
                    Ok(()) => answered = Instant::now(),
                    Err(Error::PlayerGone) if answered.elapsed() < GONE => {}
                    Err(error) => return Err(error),
                }
                if look == Look::Everything {
                    let awake = |speaker: &&Speaker| !self.silent.contains_key(&speaker.id);
                    let awake: Vec<_> = self.house.iter().filter(awake).collect();
                    subscriptions.update(&awake).await;
                }
            }
            if look == Some(Look::Everything) {
                looked = Instant::now();
            }
            // Whether one that doesn't answer has gone, we want to know soon
            let unsure = self.silent.values().any(|since| since.elapsed() < GONE);
            let calm = subscriptions.work() && !unsure;
            let rest = if calm { LOOK_ANYWAY } else { LOOK };
            look = tokio::select! {
                wanted = self.sonos.poke.wait() => {
                    // They say so themselves, and many times while somebody drags a slider
                    Some(wanted).filter(|wanted| *wanted > Look::Volumes || !subscriptions.work())
                }
                (speaker, service, body) = subscriptions.next() => {
                    self.hear(&speaker, service, &body).await
                }
                () = sleep_until(looked + rest) => Some(Look::Everything),
            };
        }
    }

    /// Takes in what a speaker says. Returns what to look at because of that.
    async fn hear(&mut self, id: &str, service: Service, body: &str) -> Option<Look> {
        let speaker = self.house.iter().find(|speaker| speaker.id == id)?;
        let player = PlayerId::new(PROTOCOL_ID, id);
        let event = match soap::parse_event(body) {
            Ok(event) => event,
            Err(error) => {
                tracing::warn!(%error, ?service, "a speaker says something odd");
                return Some(Look::Everything);
            }
        };
        let seen = match service {
            // The first event of a subscription says what we know already
            Service::ZoneGroupTopology => {
                let house = super::parse_house(event.get("ZoneGroupState")?).ok()?;
                let same = house.len() == self.house.len()
                    && house.iter().all(|now| self.house.contains(now));
                return (!same).then_some(Look::Everything);
            }
            Service::RenderingControl => {
                let last = self.volumes.get(id).copied()?;
                let level = event.number("Volume").map(|level| level.min(100) as u8);
                let muted = event.get("Mute").map(|muted| muted == "1");
                let volume = Volume {
                    level: level.unwrap_or(last.level),
                    muted: muted.unwrap_or(last.muted),
                };
                self.volumes.insert(id.into(), volume);
                Ok(Event::Volume(player, volume))
            }
            Service::GroupRenderingControl => {
                let volume = event.number("GroupVolume")?;
                Ok(Event::GroupVolume(player, volume.min(100) as u8))
            }
            Service::AvTransport => {
                // It joined a group, and has nothing of its own to say any more
                let uri = event.get("AVTransportURI").unwrap_or_default();
                if uri.starts_with("x-rincon:") {
                    return Some(Look::Everything);
                }
                let status = self.sonos.status_after(speaker, &event);
                let status = timeout(PATIENCE, status).await;
                let status = status.unwrap_or(Err(Error::PlayerGone));
                status.map(|status| Event::Status(player, status))
            }
            Service::ContentDirectory => {
                let looked = timeout(PATIENCE, self.look_at_queue(speaker)).await;
                match looked.unwrap_or(Err(Error::PlayerGone)) {
                    Ok(Some(version)) => {
                        self.queues.insert(id.into(), version);
                        return None;
                    }
                    Ok(None) => return None,
                    Err(error) => Err(error),
                }
            }
        };
        match seen {
            Ok(event) => {
                self.send(event).await;
                None
            }
            Err(error) => {
                tracing::debug!(%error, ?service, "can't look");
                Some(Look::Everything)
            }
        }
    }

    async fn search(&self) -> Result<()> {
        let txn = self.sonos.settings.read().await?;
        let host: SonosBootstrapHost = config::read(&txn).await?;
        let SonosDiscovery(search) = config::read(&txn).await?;
        drop(txn);
        let mut ask: Vec<_> = if search {
            discovery::search().await?.into_iter().collect()
        } else {
            Vec::new()
        };
        ask.extend(self.sonos.known());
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
        self.look_at_models(&house).await;
        let is_gone = |speaker: &Speaker| {
            let since = self.silent.get(&speaker.id);
            since.is_some_and(|since| since.elapsed() >= GONE)
        };
        let live = house.iter().filter(|speaker| !is_gone(speaker));
        self.send(Event::Players(
            live.map(|speaker| self.player(speaker)).collect(),
        ))
        .await;

        let this = &*self;
        let looks = house.iter().map(async |speaker| {
            let seen = timeout(PATIENCE, this.look_at(speaker, look)).await;
            seen.unwrap_or(Err(Error::PlayerGone))
        });
        for (speaker, seen) in house.iter().zip(join_all(looks).await) {
            match seen {
                Ok((volume, queue)) => {
                    self.silent.remove(&speaker.id);
                    self.volumes.insert(speaker.id.clone(), volume);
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
        self.house = house;
        Ok(())
    }

    /// One that doesn't answer now is asked again once it does.
    async fn look_at_models(&mut self, house: &[Speaker]) {
        let new = house.iter().filter(|speaker| {
            !self.icons.contains_key(&speaker.id) && !self.silent.contains_key(&speaker.id)
        });
        let looks = new.map(async |speaker| {
            let model = self.sonos.client.model(speaker.address);
            let model = timeout(PATIENCE, model).await.ok()?.ok()?;
            let icon = model.map(|model| super::icon(&model)).unwrap_or_default();
            Some((speaker.id.clone(), icon))
        });
        let found = join_all(looks).await;
        self.icons.extend(found.into_iter().flatten());
    }

    fn player(&self, speaker: &Speaker) -> Player {
        let id = |id: &str| PlayerId::new(PROTOCOL_ID, id);
        Player {
            id: id(&speaker.id),
            name: speaker.name.clone(),
            icon: self.icons.get(&speaker.id).copied().unwrap_or_default(),
            groupable: Groupable::SameProtocol,
            grouped_to: (!speaker.is_leader()).then(|| id(&speaker.leader)),
        }
    }

    /// Reports what this speaker does. Returns what to remember of that.
    async fn look_at(
        &self,
        speaker: &Speaker,
        look: Look,
    ) -> Result<(Volume, Option<QueueVersion>)> {
        let id = PlayerId::new(PROTOCOL_ID, &speaker.id);
        let volume = self.sonos.volume(speaker).await?;
        self.send(Event::Volume(id.clone(), volume)).await;
        if !speaker.is_leader() {
            return Ok((volume, None));
        }
        let group = self.sonos.group_volume(speaker).await?;
        self.send(Event::GroupVolume(id.clone(), group)).await;
        if look < Look::Everything {
            return Ok((volume, None));
        }
        let status = self.sonos.status(speaker).await?;
        self.send(Event::Status(id, status)).await;
        Ok((volume, self.look_at_queue(speaker).await?))
    }

    /// None if it's the one we knew.
    async fn look_at_queue(&self, speaker: &Speaker) -> Result<Option<QueueVersion>> {
        let page = self.sonos.queue_page(speaker, 0, 1).await?;
        let now = (page.version, page.total);
        if self.queues.get(&speaker.id) == Some(&now) {
            return Ok(None);
        }
        let queue = self.sonos.queue(speaker).await?;
        let id = PlayerId::new(PROTOCOL_ID, &speaker.id);
        self.send(Event::Queue(id, queue)).await;
        Ok(Some(now))
    }

    async fn send(&self, event: Event) {
        // Whoever listens drops us too when they stop
        let _ = self.events.send(event).await;
    }
}
