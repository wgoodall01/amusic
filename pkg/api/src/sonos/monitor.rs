//! Follows the speakers. They say what they do, so we only ask now and then whether they're still there.

use super::{PORT, PROTOCOL_ID, Queue, Sonos, lock, number_in_queue, options, soap};
use crate::config::{self, SonosBootstrapHost, SonosDiscovery};
use crate::error::Result;
use crate::player::{
    self, ActionKind, Battery, Event, FoundPlayer, Groupable, NowPlaying, Page, PageGroup,
    PlayerIcon, PlayerId, QueueEntry, QueueState, Source, TransportState, Volume,
};
use anyhow::{Context, bail};
use futures_util::future::select_ok;
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Url;

use sinuous_client::hardware_status::ChargingState;
use sinuous_client::playback::{PlaybackState, PlaybackStatus};
use sinuous_client::playback_metadata::MetadataStatus;
use sinuous_client::{Connection, EventPayload, GroupId, Household, Subscription, Topology};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::pin::pin;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, sleep_until, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use tracing::{Instrument, Span};

/// How long to wait before looking again, when there are no speakers.
const SEARCH: Duration = Duration::from_secs(30);
/// How long the speakers have to answer a search.
const ANSWER: Duration = Duration::from_secs(3);
/// How long until the other speakers surely know why one left.
const SURE: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 10_000 });
/// How often to ask each speaker something. One that restarted only says so when asked. Also the longest to wait
/// before connecting again.
const CHECK: Duration = Duration::from_secs(30);
/// How long to wait before connecting again, at first.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1000 });
/// A queue often changes many times in a row, so read it once it has been the same for this long.
const SETTLE: Duration = Duration::from_millis(500);
/// But don't wait longer than this.
const SETTLE_MAX: Duration = Duration::from_secs(3);
/// How long to leave a speaker alone after reading its queue, whatever happens to that. A long one can take
/// minutes to fill, and changes all the while.
const REST: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
/// The same after it failed to say its queue. Twice as long each time.
const RETRY: Duration = REST;
const RETRY_MAX: Duration = Duration::from_secs(60);
/// How long to wait for the speakers to say goodbye.
const HANG_UP: Duration = Duration::from_secs(3);

/// Drops the only `Household` that outlives `run`, however that ends. That closes its connection.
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
    let closed = timeout(HANG_UP, household.close()).await.is_ok();
    tracing::info!(closed, "hung up on the speakers");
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
        let connect = Vec::from_iter(ask.iter().map(|url| Box::pin(join(url))));
        // The first one that answers knows all the others
        if !connect.is_empty()
            && let Ok((household, _)) = select_ok(connect).await
        {
            let household = stay_awake(household).await;
            let count = household.topology().players.len();
            tracing::info!("found {count} Sonos speakers");
            return Ok(household);
        }
        send(events, Event::Players(Vec::new())).await;
        sleep(SEARCH).await;
    }
}

async fn join(speaker: &Url) -> Result<Household, sinuous_client::Error> {
    let connection = Connection::connect_to(speaker, options()).await?;
    Household::with_options(connection, options()).await
}

/// A portable speaker can't tell us about the others while it's asleep, so rather have another do that.
async fn stay_awake(household: Household) -> Household {
    let topology = household.topology();
    let mut sleepy = topology.players.iter().filter(|player| is_portable(player));
    let Ok(connection) = household.connection().await else {
        return household;
    };
    if sleepy.any(|player| player.websocket_url == *connection.websocket_url())
        && let Some(other) = topology.players.iter().find(|player| !is_portable(player))
        && let Ok(better) = join(&other.websocket_url).await
    {
        return better;
    }
    household
}

fn is_portable(player: &sinuous_client::groups::Player) -> bool {
    let device = player.devices.first();
    device.is_some_and(|device| icon(&device.model_display_name) == PlayerIcon::Portable)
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
    let mut awake: Vec<FoundPlayer> = Vec::new();
    let mut asleep: Vec<FoundPlayer> = Vec::new();
    let mut asks = FuturesUnordered::new();
    // Dropping one ends it
    let mut running: HashMap<Identity, DropGuard> = HashMap::new();
    loop {
        let topology = told.borrow().clone();
        let urls = topology.players.iter().map(|player| &player.websocket_url);
        *lock(&sonos.known) = urls.cloned().collect();

        let before = std::mem::replace(&mut awake, players(&topology));
        let left = before.iter().filter(|player| !has(&awake, &player.id));
        // Most likely that's why, and otherwise it's only wrong until the others have answered
        let left = left.filter(|player| player.icon == PlayerIcon::Portable);
        asleep.extend(left.map(|player| FoundPlayer {
            requires_wake: true,
            leader_id: None,
            ..player.clone()
        }));
        asleep.retain(|player| !has(&awake, &player.id));
        send(events, Event::Players([&awake[..], &asleep].concat())).await;
        let same = before.len() == awake.len() && awake.iter().all(|now| has(&before, &now.id));
        if !same {
            asks.clear();
            for sure in [false, true] {
                asks.push(async move {
                    if sure {
                        sleep(SURE).await;
                    }
                    (sure, sonos.sleepers().await)
                });
            }
        }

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
                let speaker = speaker(sonos, &me, told, events);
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
                Some((sure, sleepers)) = asks.next() => {
                    let Some(sleepers) = sleepers else { continue };
                    let before = asleep.clone();
                    let found = Vec::from_iter(sleepers.iter().map(sleeping));
                    if sure {
                        asleep.retain(|player| has(&found, &player.id));
                    }
                    // Of one that we saw awake, we know more than the others do
                    for player in found {
                        if !has(&awake, &player.id) && !has(&asleep, &player.id) {
                            asleep.push(player);
                        }
                    }
                    if asleep != before {
                        let names = Vec::from_iter(asleep.iter().map(|player| &player.name));
                        tracing::info!(?names, "speakers that are asleep");
                        send(events, Event::Players([&awake[..], &asleep].concat())).await;
                    }
                }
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

fn has(players: &[FoundPlayer], id: &PlayerId) -> bool {
    players.iter().any(|player| player.id == *id)
}

/// Only portable ones ever sleep.
fn sleeping(sleeper: &soap::Sleeper) -> FoundPlayer {
    let icon = PlayerIcon::Portable;
    let page = format!("http://{}", sleeper.address);
    FoundPlayer {
        id: PlayerId::new(PROTOCOL_ID, &sleeper.id),
        name: sleeper.name.clone(),
        icon,
        groupable: Groupable::SameProtocol,
        serial: Some(sleeper.mac.replace(':', "-")),
        ip: Some(sleeper.address.ip()),
        pages: page.parse().map_or(Vec::new(), |url| pages(&url, icon)),
        battery: sleeper.battery,
        requires_wake: true,
        leader_id: None,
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
    me: &Identity,
    told: watch::Receiver<Topology>,
    events: &mpsc::Sender<Event>,
) -> Result<()> {
    let (tell, heard) = mpsc::channel(16);
    tokio::select! {
        never = keep_in_touch(sonos, me, told.clone(), tell) => match never {},
        result = listen(sonos, me, heard, told, events) => result,
    }
}

/// The group that it leads, if any.
fn leads(topology: &Topology, me: &Identity) -> Option<GroupId> {
    let group = topology.group_of(&me.id)?;
    (group.coordinator_id == me.id).then(|| group.id.clone())
}

/// Stays connected to a speaker. Whoever drops this hangs up: a speaker that falls asleep doesn't, and would think
/// afterwards that we still know how everything is.
async fn keep_in_touch(
    sonos: &Sonos,
    me: &Identity,
    mut told: watch::Receiver<Topology>,
    tell: mpsc::Sender<sinuous_client::Event>,
) -> Infallible {
    let mut wait = AGAIN;
    loop {
        let mut answered = false;
        let Err(error) = talk(sonos, me, &mut told, &tell, &mut answered).await;
        if answered {
            wait = AGAIN;
        }
        // Once, and not every time that it's still so
        if wait == AGAIN {
            tracing::warn!(
                error = format!("{error:#}"),
                "lost the speaker, connecting again"
            );
        }
        sleep(wait).await;
        wait = (wait * 2).min(CHECK);
    }
}

/// Lets commands use this connection, for as long as it's there.
struct Open<'a>(&'a Sonos, &'a sinuous_client::PlayerId);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        lock(&self.0.open).remove(self.1);
    }
}

/// Connects to a speaker, asks it to say what it does, and passes that on. Asks now and then whether it's still
/// there.
async fn talk(
    sonos: &Sonos,
    me: &Identity,
    told: &mut watch::Receiver<Topology>,
    tell: &mpsc::Sender<sinuous_client::Event>,
    answered: &mut bool,
) -> anyhow::Result<Infallible> {
    let topology = told.borrow().clone();
    let speaker = topology.players.get(&me.id).context("it's gone")?;
    let connection = Connection::connect_to(&speaker.websocket_url, options()).await?;
    lock(&sonos.open).insert(me.id.clone(), connection.clone());
    let _open = Open(sonos, &me.id);
    // First, since a speaker says how things are as soon as we ask it to keep us posted
    let mut heard = connection.events();
    let mut closed = pin!(connection.closed());

    let mut wanted = vec![Subscription::PlayerVolume(me.id.clone())];
    // The others would only tell us about their Wi-Fi
    if is_portable(speaker) {
        wanted.push(Subscription::HardwareStatus(me.id.clone()));
    }
    let mut led = None;
    let mut leader = None;
    let mut checks = interval_at(Instant::now() + CHECK, CHECK);
    checks.set_missed_tick_behavior(MissedTickBehavior::Delay);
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
        if leads != led {
            // Those to the group that it led before end with that
            if let Some(group) = &leads {
                wanted.push(Subscription::Playback(group.clone()));
                wanted.push(Subscription::PlaybackMetadata(group.clone()));
                wanted.push(Subscription::GroupVolume(group.clone()));
            }
            led = leads;
        }
        if !wanted.is_empty() {
            tracing::debug!(?wanted, "asking it to keep us posted");
        }
        for subscription in wanted.drain(..) {
            connection.subscribe(&subscription).await?;
        }
        *answered = true;

        loop {
            tokio::select! {
                event = heard.recv() => {
                    // Whoever listens drops us too when they stop
                    let _ = tell.send(event.context("missed what it said")?).await;
                }
                () = &mut closed => bail!("it hung up"),
                _ = told.changed() => break,
                _ = checks.tick() => {
                    let began = Instant::now();
                    let check = connection.player(&me.id).get_volume().await;
                    let latency_ms = began.elapsed().as_millis() as u64;
                    tracing::debug!(latency_ms, answers = check.is_ok(), "checked that it's there");
                    check?;
                }
            }
        }
    }
}

fn players(topology: &Topology) -> Vec<FoundPlayer> {
    let id = |id: &sinuous_client::PlayerId| PlayerId::new(PROTOCOL_ID, id.as_str());
    let player = |player: &sinuous_client::groups::Player| {
        let group = topology.group_of(&player.id)?;
        let device = player.devices.first();
        let icon = icon(device.map_or("", |device| &device.model_display_name));
        Some(FoundPlayer {
            id: id(&player.id),
            name: player.name.clone(),
            groupable: Groupable::SameProtocol,
            leader_id: (group.coordinator_id != player.id).then(|| id(&group.coordinator_id)),
            icon,
            serial: device
                .map(|device| device.serial_number.clone())
                .filter(|serial| !serial.is_empty()),
            // An IPv6 address is in brackets there
            ip: player
                .websocket_url
                .host_str()
                .and_then(|host| host.trim_matches(['[', ']']).parse().ok()),
            pages: pages(&soap::url(&player.websocket_url), icon),
            battery: None,
            requires_wake: false,
        })
    };
    topology.players.iter().filter_map(player).collect()
}

/// What a speaker's own web server has. Not `/status/info`, which is empty on S2, nor `/tools.htm` and
/// `/region.htm`, which are gone.
fn pages(speaker: &Url, icon: PlayerIcon) -> Vec<PageGroup> {
    let page = |name: &str, path: &str| {
        let mut url = speaker.clone();
        url.set_path(path);
        Page {
            name: name.into(),
            url: url.into(),
        }
    };
    let mut status = vec![
        page("Status", "/status"),
        page("Info", "/info"),
        page("Support Review", "/support/review"),
    ];
    if icon == PlayerIcon::Portable {
        status.push(page("Battery", "/status/batterystatus"));
    }
    let mut upnp = vec![page("Device Description", "/xml/device_description.xml")];
    let only_for_tv = (icon == PlayerIcon::Soundbar).then_some("HTControl");
    let services = SERVICES.iter().copied().chain(only_for_tv);
    upnp.extend(services.map(|name| page(name, &format!("/xml/{name}1.xml"))));
    let group = |name: &str, pages| PageGroup {
        name: name.into(),
        pages,
    };
    vec![group("Status & Diagnostics", status), group("UPnP", upnp)]
}

const SERVICES: [&str; 14] = [
    "AlarmClock",
    "AVTransport",
    "ConnectionManager",
    "ContentDirectory",
    "DeviceProperties",
    "GroupManagement",
    "GroupRenderingControl",
    "MusicServices",
    "QPlay",
    "Queue",
    "RenderingControl",
    "SystemProperties",
    "VirtualLineIn",
    "ZoneGroupTopology",
];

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
    /// When to read its queue, if we have to.
    read: Option<Read>,
    /// When we last read it.
    read_at: Option<Instant>,
    /// How often reading it has failed in a row.
    failures: u32,
}

#[derive(Clone, Copy)]
struct Read {
    at: Instant,
    /// `at` moves when the queue changes again, but not past this.
    latest: Instant,
}

impl Heard {
    fn queue_version(&self) -> Option<&String> {
        self.playback.as_ref()?.queue_version.as_ref()
    }

    fn queue_is_old(&self) -> bool {
        let now = self.queue_version();
        now.is_some() && now != self.queue.as_ref().map(|queue| &queue.version)
    }

    fn queue_state(&self) -> QueueState {
        match self.failures {
            _ if !self.queue_is_old() => QueueState::Known,
            0 => QueueState::Reading,
            _ => QueueState::Unreadable,
        }
    }

    /// Plans to read the queue, once it stops changing. After a failure, the pause comes first.
    fn read_soon(&mut self) {
        let now = Instant::now();
        self.read = Some(match self.read {
            Some(planned) if self.failures > 0 => planned,
            None if self.failures > 0 => {
                let longer = 2_u32.saturating_pow(self.failures - 1);
                let at = now + RETRY.saturating_mul(longer).min(RETRY_MAX);
                Read { at, latest: at }
            }
            planned => {
                let latest = planned.map_or(now + SETTLE_MAX, |planned| planned.latest);
                let rested = self.read_at.map_or(now, |read_at| read_at + REST);
                let at = latest.min(now + SETTLE).max(rested);
                Read { at, latest }
            }
        });
    }
}

/// Reports what a speaker says. Only returns if it fails.
async fn listen(
    sonos: &Sonos,
    me: &Identity,
    mut heard: mpsc::Receiver<sinuous_client::Event>,
    told: watch::Receiver<Topology>,
    events: &mpsc::Sender<Event>,
) -> Result<()> {
    let id = me.player_id();
    let mut group = Heard::default();
    let mut group_id = None;
    // At most one
    let mut reads = FuturesUnordered::new();
    let mut logged = None;
    // Whichever group it leads
    let mut last_version: Option<String> = None;
    loop {
        let read_at = group.read.map(|read| read.at);
        tokio::select! {
            Some((of, began, queue)) = reads.next() => {
                // It may lead another group by now, whose queue is still to be read
                if of == group_id {
                    took_in(&mut group, began, queue);
                }
            }
            () = sleep_until(read_at.unwrap_or_else(Instant::now)),
                if read_at.is_some() && reads.is_empty() =>
            {
                group.read = None;
                // By now we may have heard that ours is the newest
                if group.queue_is_old() {
                    let of = group_id.clone();
                    let id = &id;
                    reads.push(async move {
                        let _turn = sonos.reading.lock().await;
                        let began = Instant::now();
                        let queue = async { sonos.queue(&sonos.soap_url(id)?, usize::MAX).await };
                        (of, began, queue.await)
                    });
                }
            }
            event = heard.recv() => {
                let event = event.context("nobody listens to the speaker")?;
                tracing::trace!(?event, "heard");
                if let EventPayload::PlayerVolume(volume) = &event.payload
                    && event.player_id.as_ref() == Some(&me.id)
                {
                    let volume = Volume { level: volume.volume, muted: volume.muted };
                    tracing::debug!(volume = volume.level, muted = volume.muted, "the volume changed");
                    send(events, Event::Volume(id.clone(), volume)).await;
                }
                if let EventPayload::BatteryStatus(battery) = &event.payload
                    && event.player_id.as_ref() == Some(&me.id)
                {
                    let battery = Battery {
                        percent: battery.battery_percentage.round().clamp(0.0, 100.0) as u8,
                        charging: battery.charging_state == ChargingState::Charging,
                    };
                    tracing::debug!(battery.percent, battery.charging, "its battery");
                    send(events, Event::Battery(id.clone(), battery)).await;
                }
                let leads = leads(&told.borrow(), me);
                if leads != group_id {
                    // It keeps its queue when others join or leave
                    let queue = group.queue.take().filter(|_| leads.is_some());
                    let read_at = group.read_at;
                    group = Heard { queue, read_at, ..Heard::default() };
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
                let version = group.queue_version().cloned();
                if version.is_some() && version != last_version {
                    log_version(last_version.as_deref(), version.as_deref());
                    last_version = version;
                    group.read_soon();
                }
            }
        }
        if group.queue_is_old() && group.read.is_none() && reads.is_empty() {
            group.read_soon();
        }
        if let (Some(playback), Some(about)) = (&group.playback, &group.about) {
            let now = now_playing(playback, about, &group);
            let title = now.current.as_ref().and_then(|entry| entry.title.clone());
            let brief = (now.transport, now.source, now.index, title);
            // Not only for a new position
            if logged.as_ref() != Some(&brief) {
                let (transport, source, index, title) = &brief;
                tracing::info!(?transport, ?source, index, title, "it says what it plays");
                logged = Some(brief);
            }
            send(events, Event::NowPlaying(id.clone(), now)).await;
        }
        // Without this, we don't know which queue is the newest
        if group.playback.is_some() {
            let entries = group.queue.as_ref().map(|queue| queue.entries.clone());
            let queue = player::Queue {
                entries: entries.unwrap_or_default(),
                state: group.queue_state(),
            };
            send(events, Event::Queue(id.clone(), queue)).await;
        }
    }
}

fn log_version(from: Option<&str>, to: Option<&str>) {
    tracing::debug!(from, to, "its queue has another version");
    let number = |version: Option<&str>| version?.parse::<u64>().ok();
    if let (Some(from), Some(to)) = (number(from), number(to))
        && to < from
    {
        tracing::warn!(
            from,
            to,
            "its queue's version went back, so the speaker may have restarted"
        );
    }
}

fn took_in(group: &mut Heard, began: Instant, queue: Result<Queue>) {
    let took_ms = began.elapsed().as_millis() as u64;
    match queue {
        Ok(queue) => {
            tracing::info!(
                tracks = queue.total,
                tracks_before = group.queue.as_ref().map(|queue| queue.total),
                version = queue.version,
                version_before = group.queue.as_ref().map(|queue| queue.version.as_str()),
                failures = group.failures,
                took_ms,
                "read the queue"
            );
            group.queue = Some(queue);
            group.read_at = Some(Instant::now());
            // Planned while we read, so without a rest. If it's still needed, there will be another.
            group.read = None;
            group.failures = 0;
        }
        Err(error) => {
            let error = format!("{:#}", anyhow::Error::from(error));
            group.failures = group.failures.saturating_add(1);
            // A new plan, since the one that was there didn't know of this
            group.read = None;
            group.read_soon();
            let failures = group.failures;
            let wait = group.read.map(|read| read.at - Instant::now());
            let retry_in_ms = wait.map(|wait| wait.as_millis() as u64);
            if failures == 1 {
                tracing::warn!(error, took_ms, retry_in_ms, "can't read the queue");
            } else {
                tracing::debug!(
                    error,
                    took_ms,
                    failures,
                    retry_in_ms,
                    "still can't read the queue"
                );
            }
        }
    }
}

fn now_playing(playback: &PlaybackStatus, about: &MetadataStatus, group: &Heard) -> NowPlaying {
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
    let queue = group.queue.as_ref();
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
    NowPlaying {
        transport: match playback.playback_state {
            PlaybackState::Playing => TransportState::Playing,
            PlaybackState::Paused => TransportState::Paused,
            PlaybackState::Buffering => TransportState::Loading,
            PlaybackState::Idle | PlaybackState::Unknown => TransportState::Stopped,
        },
        source,
        current: (source != Source::Nothing).then(|| in_queue.unwrap_or_else(described)),
        index: number.map(|number| number - 1),
        position_ms: playback.position_millis.map(|ms| ms as i64),
        heard_at: Instant::now(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn links_to_the_pages_that_a_speaker_has() {
        let speaker = "http://[fe80::1]:1400/".parse().unwrap();
        let names = |icon| {
            let groups = pages(&speaker, icon);
            let pages = groups.into_iter().flat_map(|group| group.pages);
            Vec::from_iter(pages.map(|page| (page.name, page.url)))
        };
        let has = |icon, name: &str| names(icon).iter().any(|(page, _)| page == name);
        let status = ("Status".into(), "http://[fe80::1]:1400/status".into());
        assert_eq!(names(PlayerIcon::Speaker)[0], status);
        assert!(has(PlayerIcon::Portable, "Battery") && !has(PlayerIcon::Speaker, "Battery"));
        assert!(has(PlayerIcon::Soundbar, "HTControl") && !has(PlayerIcon::Speaker, "HTControl"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_speaker_rests_after_its_queue_was_read() {
        let queue = || Queue {
            entries: Default::default(),
            total: 0,
            version: "1".into(),
        };
        let mut group = Heard::default();
        group.read_soon();
        assert_eq!(group.read.unwrap().at - Instant::now(), SETTLE);
        // It changes while we read
        took_in(&mut group, Instant::now(), Ok(queue()));
        group.read_soon();
        assert_eq!(group.read.unwrap().at - Instant::now(), REST);

        for wait in [RETRY, RETRY * 2, RETRY * 4] {
            took_in(&mut group, Instant::now(), Err(Error::PlayerGone));
            group.read_soon();
            assert_eq!(group.read.unwrap().at - Instant::now(), wait);
        }
    }
}
