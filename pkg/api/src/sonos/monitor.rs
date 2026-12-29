//! Knows which speakers there are, and runs a `speaker` for each.
//!
//! Every speaker says who else there is, and its task tells the others on the bus. Such a list is only a hint:
//! whether a speaker answers its own task decides if it's there. So the lists never have to agree.

use super::about::{Address, sleeping};
use super::soap::Sleeper;
use super::speaker::speaker;
use super::{PORT, Sonos, lock, options};
use crate::config::{self, SonosBootstrapHost, SonosDiscovery};
use crate::error::Result;
use crate::player::{Event, FoundPlayer};
use futures_util::future::select_ok;
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Url;
use sinuous_client::{Connection, PlayerId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{Instant, sleep, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

/// How long to wait before looking again, when there are no speakers.
const SEARCH: Duration = Duration::from_secs(60);
/// The same when we found some, but none of them stayed.
const SEARCH_AGAIN: Duration = Duration::from_secs(5);
/// How long the speakers have to answer a search.
const ANSWER: Duration = Duration::from_secs(3);
/// How long to wait before we try a speaker again that others still mention. Twice as long each time.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1000 });
const AGAIN_MAX: Duration = Duration::from_secs(60);
/// How long the speakers may disagree about who there is.
const CONVERGE: Duration = Duration::from_secs(10);

/// Everyone that a speaker knows of.
#[derive(Debug, Clone)]
pub(super) struct Directory {
    pub sent_from: PlayerId,
    pub speakers: BTreeMap<PlayerId, Presence>,
}

#[derive(Debug, Clone)]
pub(super) enum Presence {
    Online(Address),
    Asleep(Sleeper),
}

/// What the tasks of the speakers share.
pub(super) struct Monitor<'a> {
    pub sonos: &'a Sonos,
    pub events: &'a mpsc::Sender<Event>,
    pub bus: broadcast::Sender<Directory>,
    /// The players as the app knows them. A speaker's task puts it here before it reports what it does.
    shown: tokio::sync::Mutex<BTreeMap<PlayerId, FoundPlayer>>,
}

impl Monitor<'_> {
    /// Reports the players if this changed them.
    pub async fn show(&self, change: impl FnOnce(&mut BTreeMap<PlayerId, FoundPlayer>)) {
        let mut shown = self.shown.lock().await;
        let before = shown.clone();
        change(&mut shown);
        if *shown != before {
            self.send(Event::Players(shown.values().cloned().collect()))
                .await;
        }
    }

    pub async fn send(&self, event: Event) {
        // Whoever listens drops us too when they stop
        let _ = self.events.send(event).await;
    }
}

/// Lets commands through while it's there.
struct Running<'a>(&'a Sonos);

impl<'a> Running<'a> {
    fn new(sonos: &'a Sonos) -> Self {
        *lock(&sonos.awake) = Some(HashMap::new());
        Self(sonos)
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *lock(&self.0.awake) = None;
        lock(&self.0.asleep).clear();
    }
}

/// Each task owns its connection, so they all close when this ends, however it does.
pub async fn run(
    sonos: &Sonos,
    events: &mpsc::Sender<Event>,
    stop: &CancellationToken,
) -> Result<()> {
    let _running = Running::new(sonos);
    let result = tokio::select! {
        () = stop.cancelled() => Ok(()),
        result = follow(sonos, events) => result.map(|never| match never {}),
    };
    tracing::info!("hung up on the speakers");
    result
}

async fn follow(sonos: &Sonos, events: &mpsc::Sender<Event>) -> Result<Infallible> {
    let (bus, mut lists) = broadcast::channel(256);
    let monitor = Monitor {
        sonos,
        events,
        bus,
        shown: Default::default(),
    };
    let mut known = Known::default();
    let mut tasks = FuturesUnordered::new();
    let mut running: HashMap<PlayerId, Instant> = HashMap::new();
    let mut found_at: Option<Instant> = None;
    loop {
        let mut begin = known.due(&running);
        if running.is_empty() && known.said.is_empty() {
            if let Some(found_at) = found_at {
                tracing::warn!("lost every speaker, searching again");
                sleep_until(found_at + SEARCH_AGAIN).await;
            }
            begin = find(&monitor).await?;
            found_at = Some(Instant::now());
        }
        for me in begin {
            let again = known.waits.contains_key(&me.id);
            let span = me.span();
            let lists = monitor.bus.subscribe();
            running.insert(me.id.clone(), Instant::now());
            let monitor = &monitor;
            let task = async move {
                let offline = speaker(monitor, &me, lists).await;
                offline.log(again);
                me.id
            };
            tasks.push(task.instrument(span));
        }

        let asleep = known.asleep(&running);
        monitor
            .show(|shown| {
                shown.retain(|id, _| running.contains_key(id) || asleep.contains_key(id));
                for (id, sleeper) in &asleep {
                    let player = sleeping(sleeper, shown.get(id));
                    shown.insert(id.clone(), player);
                }
            })
            .await;
        *lock(&sonos.asleep) = asleep.into_values().collect();

        let next = known.next(&running);
        let left = tokio::select! {
            Some(id) = tasks.next() => Some(id),
            list = lists.recv() => {
                // Nobody drops their end, and one that we missed comes again with the next change
                if let Ok(list) = list {
                    known.take_in(list);
                }
                None
            }
            () = sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() => None,
        };
        // All that a task has heard, before what came of it
        while let Ok(list) = lists.try_recv() {
            known.take_in(list);
        }
        if let Some(id) = left {
            let began = running.remove(&id);
            known.lost(&id, began.map_or(Duration::ZERO, |began| began.elapsed()));
        }
        known.compare();
        let urls = Vec::from_iter(known.online().values().map(|address| address.url.clone()));
        if !urls.is_empty() {
            *lock(&sonos.known) = urls;
        }
    }
}

/// What the speakers say of each other.
#[derive(Default)]
struct Known {
    /// The last list of each speaker that we're connected to, with the newest at the end.
    said: Vec<Directory>,
    /// Those that we lost.
    waits: HashMap<PlayerId, Wait>,
    /// Since when the lists differ, and whether we said so.
    differ: Option<(Instant, bool)>,
}

struct Wait {
    until: Instant,
    long: Duration,
}

impl Known {
    fn take_in(&mut self, list: Directory) {
        let from = |known: &Directory| known.sent_from == list.sent_from;
        let before = self.said.iter().position(from);
        let before = before.map(|index| self.said.remove(index));
        for (id, presence) in &list.speakers {
            let was = before.as_ref().and_then(|before| before.speakers.get(id));
            // News, so it's worth trying now
            if matches!(presence, Presence::Online(_)) && !matches!(was, Some(Presence::Online(_)))
            {
                self.waits.remove(id);
            }
        }
        self.said.push(list);
    }

    fn lost(&mut self, id: &PlayerId, lived: Duration) {
        self.said.retain(|list| list.sent_from != *id);
        let before = self.waits.get(id).filter(|_| lived < AGAIN_MAX);
        let long = before.map_or(AGAIN, |wait| (wait.long * 2).min(AGAIN_MAX));
        let until = Instant::now() + long;
        self.waits.insert(id.clone(), Wait { until, long });
    }

    /// Everyone that at least one speaker says is there, and the newest address.
    fn online(&self) -> BTreeMap<&PlayerId, &Address> {
        let all = self.said.iter().flat_map(|list| &list.speakers);
        let online = all.filter_map(|(id, presence)| match presence {
            Presence::Online(address) => Some((id, address)),
            Presence::Asleep(_) => None,
        });
        online.collect()
    }

    /// Those to connect to now.
    fn due(&self, running: &HashMap<PlayerId, Instant>) -> Vec<Address> {
        let now = Instant::now();
        let due = |id| self.waits.get(id).is_none_or(|wait| wait.until <= now);
        let online = self.online().into_iter();
        let due = online.filter(|(id, _)| !running.contains_key(*id) && due(*id));
        due.map(|(_, address)| address.clone()).collect()
    }

    /// Those that we aren't connected to.
    fn asleep(&self, running: &HashMap<PlayerId, Instant>) -> BTreeMap<PlayerId, Sleeper> {
        let all = self.said.iter().flat_map(|list| &list.speakers);
        let asleep = all.filter_map(|(id, presence)| match presence {
            Presence::Asleep(sleeper) if !running.contains_key(id) => {
                Some((id.clone(), sleeper.clone()))
            }
            _ => None,
        });
        asleep.collect()
    }

    /// When there's something to do, if nothing happens until then.
    fn next(&self, running: &HashMap<PlayerId, Instant>) -> Option<Instant> {
        let online = self.online().into_keys();
        let waits = online.filter(|id| !running.contains_key(*id));
        let waits = waits.filter_map(|id| Some(self.waits.get(id)?.until));
        let warn = self.differ.filter(|(_, warned)| !warned);
        waits.chain(warn.map(|(since, _)| since + CONVERGE)).min()
    }

    /// Warns when the speakers don't agree on who's there for too long.
    fn compare(&mut self) {
        let here = |list: &Directory| {
            let speakers = list.speakers.iter();
            let online = speakers.filter(|(_, one)| matches!(one, Presence::Online(_)));
            BTreeSet::from_iter(online.map(|(id, _)| id.clone()))
        };
        let lists = Vec::from_iter(self.said.iter().map(here));
        if lists.windows(2).all(|two| two[0] == two[1]) {
            if let Some((since, true)) = self.differ.take() {
                let took_ms = since.elapsed().as_millis() as u64;
                tracing::info!(took_ms, "the speakers agree again on who's there");
            }
            return;
        }
        let (since, warned) = self.differ.get_or_insert((Instant::now(), false));
        if *warned || since.elapsed() < CONVERGE {
            return;
        }
        *warned = true;
        let online = self.online();
        let name = |id: &PlayerId| match online.get(id) {
            Some(address) => address.name.clone(),
            None => id.to_string(),
        };
        let senders = self.said.iter().map(|list| name(&list.sent_from));
        let lists = lists.iter().map(|ids| Vec::from_iter(ids.iter().map(name)));
        let lists = BTreeMap::from_iter(senders.zip(lists));
        tracing::warn!(?lists, "the speakers don't agree on who's there");
    }
}

/// Looks until any speaker answers, and asks it who there is.
async fn find(monitor: &Monitor<'_>) -> Result<Vec<Address>> {
    let sonos = monitor.sonos;
    loop {
        let txn = sonos.settings.read().await?;
        let host: SonosBootstrapHost = config::read(&txn).await?;
        let SonosDiscovery(search) = config::read(&txn).await?;
        drop(txn);
        let mut ask = lock(&sonos.known).clone();
        ask.extend(host.address().and_then(socket_url));
        if search {
            // Any one of them will do
            let mut found = sinuous_client::discover_stream(ANSWER).await?;
            ask.extend(found.next().await.map(|speaker| speaker.websocket_url));
        }
        let connect = Vec::from_iter(ask.iter().map(|url| Box::pin(everyone(url))));
        if !connect.is_empty()
            && let Ok((found, _)) = select_ok(connect).await
            && !found.is_empty()
        {
            let names = Vec::from_iter(found.iter().map(|speaker| &speaker.name));
            tracing::info!(?names, "found Sonos speakers");
            return Ok(found);
        }
        tracing::debug!(asked = ask.len(), "found no speakers");
        // Also when there were none: they may be from before this monitor began
        monitor.shown.lock().await.clear();
        monitor.send(Event::Players(Vec::new())).await;
        sleep(SEARCH).await;
    }
}

async fn everyone(speaker: &Url) -> Result<Vec<Address>, sinuous_client::Error> {
    let connection = Connection::connect_to(speaker, options()).await?;
    let groups = connection.get_groups().await?;
    Ok(groups.players.iter().map(Address::of).collect())
}

fn socket_url(speaker: SocketAddr) -> Option<Url> {
    let url = match speaker.port() {
        PORT => format!(
            "wss://{}/websocket/api",
            SocketAddr::new(speaker.ip(), 1443)
        ),
        // Only pretend speakers have another
        _ => format!("ws://{speaker}/websocket/api"),
    };
    url.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everyone that this speaker says is there.
    fn list(sent_from: &str, online: &[&str]) -> Directory {
        let address = |id: &&str| Address {
            id: (*id).into(),
            name: id.to_string(),
            url: "ws://127.0.0.1".parse().unwrap(),
            serial: String::new(),
        };
        let online = online.iter().map(address);
        let online = online.map(|address| (address.id.clone(), Presence::Online(address)));
        Directory {
            sent_from: sent_from.into(),
            speakers: online.collect(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn tries_a_lost_speaker_less_often_until_theres_news() {
        let mut known = Known::default();
        let running = HashMap::from([("den".into(), Instant::now())]);
        let porch = PlayerId::from("porch");
        known.take_in(list("den", &["den", "porch"]));
        assert_eq!(known.due(&running)[0].id, porch);
        for wait in [AGAIN, AGAIN * 2, AGAIN * 4] {
            known.lost(&porch, Duration::ZERO);
            // The same again is no news
            known.take_in(list("den", &["den", "porch"]));
            assert!(known.due(&running).is_empty());
            assert_eq!(known.next(&running), Some(Instant::now() + wait));
            sleep(wait).await;
            assert_eq!(known.due(&running).len(), 1);
        }
        for _ in 0..20 {
            known.lost(&porch, Duration::ZERO);
        }
        assert_eq!(known.next(&running), Some(Instant::now() + AGAIN_MAX));
        // Nobody mentions it, and then somebody does
        known.take_in(list("den", &["den"]));
        assert_eq!(known.next(&running), None);
        known.take_in(list("den", &["den", "porch"]));
        assert_eq!(known.due(&running).len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn notices_when_the_speakers_disagree() {
        let mut known = Known::default();
        let running = HashMap::from([
            ("den".into(), Instant::now()),
            ("porch".into(), Instant::now()),
        ]);
        known.take_in(list("den", &["den", "porch"]));
        known.take_in(list("porch", &["porch"]));
        known.compare();
        assert_eq!(known.next(&running), Some(Instant::now() + CONVERGE));
        sleep(CONVERGE).await;
        known.compare();
        assert!(matches!(known.differ, Some((_, true))));
        // It only says so once
        assert_eq!(known.next(&running), None);
        known.take_in(list("porch", &["den", "porch"]));
        known.compare();
        assert!(known.differ.is_none());
    }
}
