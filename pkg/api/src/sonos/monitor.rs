//! Follows the speakers. They say what they do, so we only ask now and then whether they're still there.

use super::{PORT, PROTOCOL_ID, Queue, Sonos, lock, number_in_queue};
use crate::config::{self, SonosBootstrapHost, SonosDiscovery};
use crate::error::Result;
use crate::player::{
    ActionKind, Event, Groupable, PlayState, Player, PlayerIcon, PlayerId, QueueEntry, Source,
    Status, Volume,
};
use anyhow::{Context, anyhow};
use futures_util::future::select_ok;
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Url;
use sinuous_client::playback::{PlaybackState, PlaybackStatus};
use sinuous_client::playback_metadata::MetadataStatus;
use sinuous_client::{
    ConnectOptions, Connection, EventPayload, GroupId, Household, Subscription, Topology,
};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::{sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use tracing::{Instrument, Span};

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
    let result = tokio::select! {
        () = stop.cancelled() => Ok(()),
        result = follow(sonos, &household, events) => result,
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

/// Reports who there is, and runs a `speaker` for each. Only returns if it fails.
async fn follow(sonos: &Sonos, household: &Household, events: &mpsc::Sender<Event>) -> Result<()> {
    let mut changes = household.topology_updates();
    let first = changes.borrow_and_update().clone();
    // They get it from us, so that everybody has heard of a player before what it does
    let told = watch::Sender::new(first);
    let mut speakers = FuturesUnordered::new();
    // Dropping one ends it
    let mut running: HashMap<Identity, DropGuard> = HashMap::new();
    loop {
        let topology = told.borrow().clone();
        let urls = topology.players.iter().map(|player| &player.websocket_url);
        *lock(&sonos.known) = urls.cloned().collect();
        send(events, Event::Players(players(&topology))).await;

        let here: Vec<_> = topology.players.iter().map(Identity::of).collect();
        running.retain(|speaker, _| here.contains(speaker));
        for me in here {
            if running.contains_key(&me) {
                continue;
            }
            let stop = CancellationToken::new();
            running.insert(me.clone(), stop.clone().drop_guard());
            let (span, told) = (me.span(), told.subscribe());
            let speaker = async move {
                tracing::info!("found a speaker");
                let speaker = speaker(sonos, household, &me, told, events);
                let end = stop.run_until_cancelled(speaker).await;
                if end.is_none() {
                    tracing::info!("the speaker is gone, or has another name or address");
                }
                end.unwrap_or(Ok(()))
            };
            speakers.push(speaker.instrument(span));
        }

        loop {
            tokio::select! {
                Some(end) = speakers.next() => end?,
                changed = changes.changed() => {
                    changed.context("the speakers hung up")?;
                    told.send_replace(changes.borrow_and_update().clone());
                    break;
                }
                () = sleep(CHECK) => {
                    // The one that tells us of the others
                    household.connection().await?.get_groups().await?;
                }
            }
        }
    }
}

/// What a speaker is called and where it is. With another, it's as if it were a new one.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Identity {
    id: sinuous_client::PlayerId,
    name: String,
    ip: String,
    serial: String,
}

impl Identity {
    pub(super) fn of(player: &sinuous_client::groups::Player) -> Self {
        let device = player.devices.first();
        Self {
            id: player.id.clone(),
            name: player.name.clone(),
            ip: player.websocket_url.host_str().unwrap_or_default().into(),
            serial: device.map_or(String::new(), |device| device.serial_number.clone()),
        }
    }

    fn player_id(&self) -> PlayerId {
        PlayerId::new(PROTOCOL_ID, self.id.as_str())
    }

    /// Around everything that has to do with this speaker, whoever wants it.
    pub(super) fn span(&self) -> Span {
        let Self {
            name, ip, serial, ..
        } = self;
        tracing::info_span!("speaker", player_id = %self.player_id(), speaker = name, ip, serial)
    }
}

/// The one task for a speaker. Only returns if it fails.
async fn speaker(
    sonos: &Sonos,
    household: &Household,
    me: &Identity,
    told: watch::Receiver<Topology>,
    events: &mpsc::Sender<Event>,
) -> Result<()> {
    // First, since a speaker says how things are as soon as we ask it to keep us posted
    let heard = household.events();
    tokio::select! {
        never = keep_in_touch(household, me, told.clone()) => match never {},
        result = listen(sonos, me, heard, told, events) => result,
    }
}

/// The group that it leads, if any.
fn leads(topology: &Topology, me: &Identity) -> Option<GroupId> {
    let group = topology.group_of(&me.id)?;
    (group.coordinator_id == me.id).then(|| group.id.clone())
}

/// Asks a speaker to say what it does, and now and then whether it's still there.
async fn keep_in_touch(
    household: &Household,
    me: &Identity,
    mut told: watch::Receiver<Topology>,
) -> Infallible {
    let mut led = None;
    let mut leader = None;
    let mut answers = true;
    loop {
        let topology = told.borrow_and_update().clone();
        let group = topology.group_of(&me.id);
        let now = group.map(|group| group.coordinator_id.clone());
        if now != leader {
            let name = now.as_ref().and_then(|id| topology.players.get(id));
            if now.as_ref().is_some_and(|id| *id != me.id) {
                let name = name.map(|leader| leader.name.as_str());
                tracing::info!(leader = name, "it's in a group");
            } else if leader.is_some() {
                tracing::info!("it's no longer in another speaker's group");
            }
            leader = now;
        }

        let leads = leads(&topology, me);
        let mut wanted = vec![Subscription::PlayerVolume(me.id.clone())];
        if let Some(group) = &leads {
            wanted.push(Subscription::Playback(group.clone()));
            wanted.push(Subscription::PlaybackMetadata(group.clone()));
            wanted.push(Subscription::GroupVolume(group.clone()));
        }
        let have = household.subscriptions();
        // Another speaker may have led this group before, and we don't know what it said
        let new = |wanted: &Subscription| {
            leads != led && !matches!(wanted, Subscription::PlayerVolume(_))
        };
        wanted.retain(|wanted| new(wanted) || !have.contains(wanted));
        let mut problem = None;
        for subscription in &wanted {
            // It may be asleep. There's another try after the next check.
            if let Err(error) = household.subscribe(subscription).await {
                problem = Some(error);
                break;
            }
        }
        led = if problem.is_none() { leads } else { None };

        if timeout(CHECK, told.changed()).await.is_err() {
            let check = async { household.player(&me.id).await?.get_volume().await };
            problem = check.await.err().or(problem);
        }
        // Once, and not every time that it's still so
        match &problem {
            Some(error) if answers => tracing::warn!(%error, "the speaker doesn't answer"),
            None if !answers => tracing::info!("the speaker answers again"),
            _ => {}
        }
        answers = problem.is_none();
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

/// Reports what a speaker says. Only returns if it fails.
async fn listen(
    sonos: &Sonos,
    me: &Identity,
    mut heard: broadcast::Receiver<sinuous_client::Event>,
    told: watch::Receiver<Topology>,
    events: &mpsc::Sender<Event>,
) -> Result<()> {
    let id = me.player_id();
    let mut group = Heard::default();
    let mut group_id = None;
    // At most one
    let mut reads = FuturesUnordered::new();
    let mut logged = None;
    loop {
        let read: Option<Result<Queue>> = tokio::select! {
            Some((of, queue)) = reads.next() => {
                group.reading = false;
                // It may lead another group by now, whose queue is still to be read
                (of == group_id).then_some(queue)
            }
            event = heard.recv() => {
                let event = event.map_err(|error| anyhow!("missed what a speaker said: {error}"))?;
                tracing::trace!(?event, "heard");
                if let EventPayload::PlayerVolume(volume) = &event.payload
                    && event.player_id.as_ref() == Some(&me.id)
                {
                    let volume = Volume { level: volume.volume, muted: volume.muted };
                    tracing::debug!(volume = volume.level, muted = volume.muted, "the volume changed");
                    send(events, Event::Volume(id.clone(), volume)).await;
                }
                let leads = leads(&told.borrow(), me);
                if leads != group_id {
                    let reading = group.reading;
                    group = Heard { reading, ..Heard::default() };
                    group_id = leads;
                }
                if group_id.is_none() || event.group_id != group_id {
                    continue;
                }
                match event.payload {
                    EventPayload::GroupVolume(volume) => {
                        send(events, Event::GroupVolume(id.clone(), volume.volume)).await;
                        continue;
                    }
                    EventPayload::PlaybackStatus(status) => group.playback = Some(status),
                    EventPayload::MetadataStatus(about) => group.about = Some(about),
                    _ => continue,
                }
                None
            }
        };
        let mut failed = false;
        match read {
            Some(Ok(queue)) => {
                tracing::debug!(tracks = queue.total, "read the queue");
                group.queue = Some(queue);
            }
            // It says something again soon enough
            Some(Err(error)) => {
                let error: anyhow::Error = error.into();
                tracing::warn!("can't read the queue: {error:#}");
                failed = true;
            }
            None => {}
        }
        if group.queue_is_old() && !group.reading && !failed {
            group.reading = true;
            let of = group_id.clone();
            reads.push(async {
                sleep(SETTLE).await;
                let queue = async { sonos.queue(&sonos.soap_url(&id)?, usize::MAX).await };
                (of, queue.await)
            });
        }
        if let (Some(playback), Some(about)) = (&group.playback, &group.about) {
            let status = status(playback, about, group.queue.as_ref());
            let title = status.current.as_ref().and_then(|now| now.title.clone());
            let now = (status.state, status.source, status.index, title);
            // Not only for a new position
            if logged.as_ref() != Some(&now) {
                let (state, source, index, title) = &now;
                tracing::info!(?state, ?source, index, title, "it says what it plays");
                logged = Some(now);
            }
            send(events, Event::Status(id.clone(), status)).await;
        }
        if let Some(queue) = &group.queue {
            send(events, Event::Queue(id.clone(), queue.entries.clone())).await;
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
