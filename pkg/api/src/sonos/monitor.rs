//! Follows the speakers. They say what they do, so we only ask now and then whether they're still there.

use super::{PORT, PROTOCOL_ID, Queue, Sonos, lock, number_in_queue, soap};
use crate::config::{self, SonosBootstrapHost, SonosDiscovery};
use crate::error::Result;
use crate::player::{
    ActionKind, Event, Groupable, PlayState, Player, PlayerIcon, PlayerId, QueueEntry, Source,
    Status, Volume,
};
use anyhow::anyhow;
use futures_util::future::{BoxFuture, join_all, select_ok};
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Url;
use sinuous_client::playback::{PlaybackState, PlaybackStatus};
use sinuous_client::playback_metadata::MetadataStatus;
use sinuous_client::{
    ConnectOptions, Connection, EventPayload, GroupId, Household, Subscription, Topology,
};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

/// How long to wait before looking again, when there are no speakers.
const SEARCH: Duration = Duration::from_secs(30);
/// How long the speakers have to answer a search.
const ANSWER: Duration = Duration::from_secs(3);
/// How often to ask each speaker something. One that restarted only says so when asked.
const CHECK: Duration = Duration::from_secs(30);
/// A queue often changes many times in a row, so wait a little before reading it.
const SETTLE: Duration = Duration::from_millis(250);
/// How long to wait for the speakers to say goodbye.
const HANG_UP: Duration = Duration::from_secs(3);

/// Drops the only `Household` that outlives `run`, however that ends. That closes every connection.
struct Hold<'a>(&'a Sonos);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        *lock(&self.0.household) = None;
    }
}

pub async fn run(
    sonos: &Sonos,
    events: &mpsc::Sender<Event>,
    stop: &CancellationToken,
) -> Result<()> {
    let household = tokio::select! {
        () = stop.cancelled() => return Ok(()),
        found = find(sonos, events) => found?,
    };
    let _hold = Hold(sonos);
    *lock(&sonos.household) = Some(household.clone());
    let heard = household.events();
    let result = tokio::select! {
        () = stop.cancelled() => Ok(()),
        result = follow(sonos, &household, events) => result,
        result = listen(sonos, &household, heard, events) => result,
    };
    let _ = timeout(HANG_UP, household.close()).await;
    result
}

async fn find(sonos: &Sonos, events: &mpsc::Sender<Event>) -> Result<Household> {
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
        let options = ConnectOptions::default()
            .connect_timeout(Duration::from_secs(3))
            .request_timeout(Duration::from_secs(5));
        let connect = ask.iter().map(|url| {
            let options = options.clone();
            Box::pin(async move {
                let connection = Connection::connect_to(url, options.clone()).await?;
                Household::with_options(connection, options).await
            })
        });
        let connect = Vec::from_iter(connect);
        // The first one that answers knows all the others
        if !connect.is_empty()
            && let Ok((household, _)) = select_ok(connect).await
        {
            let count = household.topology().players.len();
            tracing::info!("found {count} Sonos speakers");
            return Ok(household);
        }
        send(events, Event::Players(Vec::new())).await;
        sleep(SEARCH).await;
    }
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

/// Reports who there is, and asks all of them to say what they do. Only returns if it fails.
async fn follow(sonos: &Sonos, household: &Household, events: &mpsc::Sender<Event>) -> Result<()> {
    let mut changes = household.topology_updates();
    loop {
        let topology = changes.borrow_and_update().clone();
        let urls = topology.players.iter().map(|player| &player.websocket_url);
        *lock(&sonos.known) = urls.cloned().collect();
        send(events, Event::Players(players(&topology))).await;

        let speakers = topology.players.iter().map(|player| player.id.clone());
        let mut wanted: Vec<_> = speakers.map(Subscription::PlayerVolume).collect();
        for group in &topology.groups {
            wanted.push(Subscription::Playback(group.id.clone()));
            wanted.push(Subscription::PlaybackMetadata(group.id.clone()));
            wanted.push(Subscription::GroupVolume(group.id.clone()));
        }
        let have = household.subscriptions();
        wanted.retain(|subscription| !have.contains(subscription));
        join_all(wanted.iter().map(async |subscription| {
            if let Err(error) = household.subscribe(subscription).await {
                // It may be asleep. There's another try after the next check.
                tracing::debug!(%error, ?subscription, "a Sonos speaker can't be followed");
            }
        }))
        .await;

        if timeout(CHECK, changes.changed()).await.is_err() {
            let check = topology
                .players
                .iter()
                .map(async |player| household.player(&player.id).await?.get_volume().await);
            join_all(check).await;
            // The one that tells us of the others
            household.connection().await?.get_groups().await?;
        }
    }
}

fn players(topology: &Topology) -> Vec<Player> {
    let id = |id: &sinuous_client::PlayerId| PlayerId::new(PROTOCOL_ID, id.as_str());
    let player = |player: &sinuous_client::groups::Player| {
        let group = topology.group_of(&player.id)?;
        let model = player.devices.first();
        Some(Player {
            id: id(&player.id),
            name: player.name.clone(),
            icon: icon(model.map_or("", |device| &device.model_display_name)),
            groupable: Groupable::SameProtocol,
            grouped_to: (group.coordinator_id != player.id).then(|| id(&group.coordinator_id)),
        })
    };
    topology.players.iter().filter_map(player).collect()
}

fn icon(model: &str) -> PlayerIcon {
    let is = |names: &[&str]| {
        let mut words = model.split_whitespace();
        words.any(|word| names.iter().any(|name| word.eq_ignore_ascii_case(name)))
    };
    if is(&["Arc", "Beam", "Playbar", "Playbase", "Ray"]) {
        PlayerIcon::Soundbar
    } else if is(&["Move", "Roam"]) {
        PlayerIcon::Portable
    } else {
        PlayerIcon::Speaker
    }
}

/// What a group last said.
#[derive(Default)]
struct Heard {
    playback: Option<PlaybackStatus>,
    about: Option<MetadataStatus>,
    queue: Option<Queue>,
    reading: bool,
}

impl Heard {
    fn queue_is_old(&self) -> bool {
        let now = self
            .playback
            .as_ref()
            .and_then(|p| p.queue_version.as_ref());
        now.is_some() && now != self.queue.as_ref().map(|queue| &queue.version)
    }
}

/// Reports what the speakers say. Only returns if it fails.
async fn listen(
    sonos: &Sonos,
    household: &Household,
    mut heard: broadcast::Receiver<sinuous_client::Event>,
    events: &mpsc::Sender<Event>,
) -> Result<()> {
    let mut groups: HashMap<GroupId, Heard> = HashMap::new();
    let mut reads: FuturesUnordered<BoxFuture<(GroupId, Result<Queue>)>> = FuturesUnordered::new();
    loop {
        let (id, read) = tokio::select! {
            Some((id, queue)) = reads.next() => (id, Some(queue)),
            event = heard.recv() => {
                let event = event.map_err(|error| anyhow!("missed what a speaker said: {error}"))?;
                if let (Some(id), EventPayload::PlayerVolume(volume)) = (&event.player_id, &event.payload) {
                    let id = PlayerId::new(PROTOCOL_ID, id.as_str());
                    let volume = Volume { level: volume.volume, muted: volume.muted };
                    send(events, Event::Volume(id, volume)).await;
                }
                let Some(id) = event.group_id else { continue };
                match event.payload {
                    EventPayload::GroupVolume(volume) => {
                        if let Some(leader) = household.topology().coordinator(&id) {
                            let leader = PlayerId::new(PROTOCOL_ID, leader.id.as_str());
                            send(events, Event::GroupVolume(leader, volume.volume)).await;
                        }
                        continue;
                    }
                    EventPayload::PlaybackStatus(status) => {
                        groups.entry(id.clone()).or_default().playback = Some(status);
                    }
                    EventPayload::MetadataStatus(about) => {
                        groups.entry(id.clone()).or_default().about = Some(about);
                    }
                    _ => continue,
                }
                (id, None)
            }
        };
        let topology = household.topology();
        groups.retain(|id, _| topology.groups.contains_key(id));
        let (Some(group), Some(leader)) = (groups.get_mut(&id), topology.coordinator(&id)) else {
            continue;
        };
        let mut failed = false;
        if let Some(read) = read {
            group.reading = false;
            match read {
                Ok(queue) => group.queue = Some(queue),
                // It says something again soon enough
                Err(error) => {
                    tracing::debug!(%error, "can't read a queue");
                    failed = true;
                }
            }
        }
        if group.queue_is_old() && !group.reading && !failed {
            group.reading = true;
            let url = soap::url(&leader.websocket_url);
            reads.push(Box::pin(async move {
                sleep(SETTLE).await;
                (id, sonos.queue(&url, usize::MAX).await)
            }));
        }
        let leader = PlayerId::new(PROTOCOL_ID, leader.id.as_str());
        if let (Some(playback), Some(about)) = (&group.playback, &group.about) {
            let status = status(playback, about, group.queue.as_ref());
            send(events, Event::Status(leader.clone(), status)).await;
        }
        if let Some(queue) = &group.queue {
            send(events, Event::Queue(leader, queue.entries.clone())).await;
        }
    }
}

fn status(playback: &PlaybackStatus, about: &MetadataStatus, queue: Option<&Queue>) -> Status {
    let number = number_in_queue(playback);
    let container = about.container.as_ref();
    let kind = container.and_then(|container| container.r#type.as_deref());
    let whole = container.and_then(|container| container.name.clone());
    let track = about.current_item.as_ref().map(|item| &item.track);
    let source = if number.is_some() {
        Source::Queue
    } else if kind.is_some_and(|kind| kind.starts_with("linein.homeTheater")) {
        Source::Tv
    } else if track.is_some() || whole.is_some() || about.stream_info.is_some() {
        Source::Other
    } else {
        Source::Nothing
    };
    // The queue has the address of the file, which tells us what it is in a library
    let queue = queue.filter(|queue| Some(&queue.version) == playback.queue_version.as_ref());
    let in_queue = queue.and_then(|queue| queue.entries.get(number? - 1).cloned());
    let described = || {
        let title = track.and_then(|track| track.name.clone());
        let artist = track.and_then(|track| track.artist.as_ref());
        let album = track.and_then(|track| track.album.as_ref());
        let duration = track.and_then(|track| track.duration_millis);
        QueueEntry {
            url: String::new(),
            // A station has its own name, and mostly what's on now
            title: title.or(about.stream_info.clone()).or(whole.clone()),
            artist: artist.map(|artist| artist.name.clone()),
            album: album.map(|album| album.name.clone()).or(whole.clone()),
            duration_ms: duration.map(|ms| ms as i64).filter(|ms| *ms > 0),
        }
    };
    let can = playback.available_playback_actions;
    let can = [
        (can.can_play, ActionKind::Play),
        (can.can_pause, ActionKind::Pause),
        (can.can_stop, ActionKind::Stop),
        (can.can_skip, ActionKind::Next),
        (can.can_skip_to_previous, ActionKind::Previous),
        (can.can_seek, ActionKind::Seek),
        (number.is_some(), ActionKind::Jump),
    ];
    Status {
        state: match playback.playback_state {
            PlaybackState::Playing => PlayState::Playing,
            PlaybackState::Paused => PlayState::Paused,
            PlaybackState::Buffering => PlayState::Loading,
            PlaybackState::Idle | PlaybackState::Unknown => PlayState::Stopped,
        },
        source,
        current: (source != Source::Nothing).then(|| in_queue.unwrap_or_else(described)),
        index: number.map(|number| number - 1),
        position_ms: playback.position_millis.map(|ms| ms as i64),
        can: can
            .iter()
            .filter(|(can, _)| *can)
            .map(|(_, kind)| *kind)
            .collect(),
    }
}

async fn send(events: &mpsc::Sender<Event>, event: Event) {
    // Whoever listens drops us too when they stop
    let _ = events.send(event).await;
}
