//! The one task for a speaker. It owns the connection to it, and ends when the speaker goes offline.

use super::about::{Address, Itself};
use super::monitor::{Directory, Monitor, Presence};
use super::{Awake, Queue, Sonos, lock, number_in_queue, options, player_id, soap};
use crate::error::Result;
use crate::player::{
    self, ActionKind, Battery, Event, NowPlaying, PlayerIcon, QueueEntry, QueueState, Source,
    TransportState, Volume,
};
use anyhow::{Context, bail};
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Url;
use sinuous_client::groups::Groups;
use sinuous_client::hardware_status::ChargingState;
use sinuous_client::playback::{PlaybackState, PlaybackStatus};
use sinuous_client::playback_metadata::MetadataStatus;
use sinuous_client::{Connection, EventPayload, PlayerId, Subscription};
use std::convert::Infallible;
use std::pin::pin;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout};
use tracing::Span;

/// How often to ask a speaker something, or we wouldn't notice that it lost its power.
const HEARTBEAT: Duration = Duration::from_secs(60);
/// The same when the others make us doubt that it's there. Also how long a connection has to last until we take
/// it for a good one.
const HEARTBEAT_MIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 5000 });
/// How long a speaker has to answer that.
const HEARTBEAT_ANSWER: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 2000 });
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

/// Why a speaker's task ended.
pub(super) struct Offline {
    why: Why,
    contact: Contact,
}

enum Why {
    /// The speaker that says so.
    Asleep(PlayerId),
    /// It doesn't answer, not even on a new connection.
    Gone(anyhow::Error),
}

/// How we've been getting on with a speaker.
#[derive(Default)]
struct Contact {
    /// How often we connected, and it said who it is.
    connections: u32,
    connected_at: Option<Instant>,
    heard_at: Option<Instant>,
    /// When it last answered a heartbeat, and how fast.
    heartbeat: Option<(Instant, Duration)>,
}

impl Offline {
    /// `again` if we lost it before, and nobody has said since that it's back.
    pub fn log(&self, again: bool) {
        let ago = |at: Option<Instant>| at.map(|at| at.elapsed().as_millis() as u64);
        let Contact {
            connections,
            connected_at,
            heard_at,
            heartbeat,
        } = self.contact;
        let connected_ms = ago(connected_at);
        let heard_ms_ago = ago(heard_at);
        let heartbeat_ms_ago = ago(heartbeat.map(|(at, _)| at));
        let heartbeat_took_ms = heartbeat.map(|(_, took)| took.as_millis() as u64);
        let (state, found_out) = match &self.why {
            Why::Asleep(said_by) => ("asleep", format!("{said_by} said so")),
            Why::Gone(error) => ("gone", format!("{error:#}")),
        };
        // Once, and not every time that we try
        if again && connections == 0 {
            tracing::debug!(state, found_out, "the speaker is still offline");
            return;
        }
        tracing::info!(
            state,
            found_out,
            connections,
            connected_ms,
            heard_ms_ago,
            heartbeat_ms_ago,
            heartbeat_took_ms,
            "the speaker went offline"
        );
    }
}

/// Follows a speaker until it goes offline.
pub(super) async fn speaker(
    monitor: &Monitor<'_>,
    me: &Address,
    lists: broadcast::Receiver<Directory>,
) -> Offline {
    // Sent again when the others doubt that it's there
    let url = watch::Sender::new(me.url.clone());
    let contact = Mutex::default();
    let (tell, heard) = mpsc::channel(16);
    let why = tokio::select! {
        said_by = heed(&me.id, lists, &url) => Why::Asleep(said_by),
        error = keep_in_touch(monitor, me, url.subscribe(), &tell, &contact) => Why::Gone(error),
        never = listen(monitor, me, heard) => match never {},
    };
    let contact = std::mem::take(&mut *lock(&contact));
    Offline { why, contact }
}

/// Follows what the others say of this speaker, until one of them says that it's asleep. It wouldn't tell us itself,
/// nor hang up.
async fn heed(
    me: &PlayerId,
    mut lists: broadcast::Receiver<Directory>,
    url: &watch::Sender<Url>,
) -> PlayerId {
    loop {
        let list = match lists.recv().await {
            Ok(list) if list.sent_from != *me => list,
            Ok(_) => continue,
            Err(_) => {
                // Whatever we missed
                url.send_modify(|_| {});
                continue;
            }
        };
        match list.speakers.get(me) {
            Some(Presence::Asleep(_)) => return list.sent_from,
            Some(Presence::Online(address)) => {
                url.send_if_modified(|url| {
                    let moved = *url != address.url;
                    if moved {
                        tracing::info!(said_by = %list.sent_from, to = %address.url, "it may have another address");
                        *url = address.url.clone();
                    }
                    moved
                });
            }
            None => {
                tracing::debug!(said_by = %list.sent_from, "another speaker doesn't know of it");
                url.send_modify(|_| {});
            }
        }
    }
}

/// Stays connected to a speaker. Whoever drops this hangs up.
async fn keep_in_touch(
    monitor: &Monitor<'_>,
    me: &Address,
    mut url: watch::Receiver<Url>,
    tell: &mpsc::Sender<sinuous_client::Event>,
    contact: &Mutex<Contact>,
) -> anyhow::Error {
    loop {
        lock(contact).connected_at = None;
        let Err(error) = talk(monitor, me, &mut url, tell, contact).await;
        let connected_at = lock(contact).connected_at;
        if connected_at.is_none_or(|at| at.elapsed() < HEARTBEAT_MIN) {
            return error;
        }
        tracing::warn!(
            error = format!("{error:#}"),
            "lost the speaker, connecting again"
        );
    }
}

/// Lets commands use this connection, for as long as it's there.
struct Open<'a>(&'a Sonos, &'a PlayerId);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        if let Some(awake) = &mut *lock(&self.0.awake) {
            awake.remove(self.1);
        }
    }
}

/// Connects to a speaker, asks it to say what it does, and passes that on. Tells the others who it knows of.
async fn talk(
    monitor: &Monitor<'_>,
    me: &Address,
    url: &mut watch::Receiver<Url>,
    tell: &mpsc::Sender<sinuous_client::Event>,
    contact: &Mutex<Contact>,
) -> anyhow::Result<Infallible> {
    let sonos = monitor.sonos;
    let at = url.borrow_and_update().clone();
    let connection = Connection::connect_to(&at, options()).await?;
    let soap = &soap::url(&at);
    let _open = Open(sonos, &me.id);
    // First, since a speaker says how things are as soon as we ask it to keep us posted
    let mut heard = connection.events();
    let mut closed = pin!(connection.closed());
    connection.subscribe(&Subscription::Groups).await?;

    let mut led = None;
    let mut asleep = Vec::new();
    // At most one of each
    let mut asks = FuturesUnordered::new();
    let mut beats = FuturesUnordered::new();
    let mut last_beat = Instant::now();
    let mut next_beat = last_beat + HEARTBEAT;
    loop {
        tokio::select! {
            event = heard.recv() => {
                let event = event.context("missed what it said")?;
                lock(contact).heard_at = Some(Instant::now());
                let EventPayload::Groups(groups) = &event.payload else {
                    // Whoever listens drops us too when they stop
                    let _ = tell.send(event).await;
                    continue;
                };
                let Some(itself) = Itself::of(groups, &me.id).filter(|_| !groups.partial) else {
                    tracing::debug!(groups.partial, "it doesn't know everyone yet");
                    continue;
                };
                let first = lock(contact).connected_at.is_none();
                if first {
                    let mut contact = lock(contact);
                    contact.connected_at = Some(Instant::now());
                    contact.connections += 1;
                }
                let awake = Awake {
                    connection: connection.clone(),
                    address: Address::of(itself.player),
                    leader: itself.group.coordinator_id.clone(),
                    group: itself.group.id.clone(),
                };
                if let Some(all) = &mut *lock(&sonos.awake) {
                    all.insert(me.id.clone(), awake);
                }
                let leads = itself.leads().cloned();
                let portable = itself.icon() == PlayerIcon::Portable;
                let groups = groups.clone();
                // Before it can say anything else, since that's about a player that nobody has heard of
                let _ = tell.send(event).await;

                let mut wanted = Vec::new();
                if first {
                    wanted.push(Subscription::PlayerVolume(me.id.clone()));
                    // The others would only tell us about their Wi-Fi
                    if portable {
                        wanted.push(Subscription::HardwareStatus(me.id.clone()));
                    }
                }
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
                for subscription in wanted {
                    match connection.subscribe(&subscription).await {
                        // It leads another by now, and is about to say so
                        Err(sinuous_client::Error::GroupCoordinatorChanged(_)) => led = None,
                        done => done?,
                    }
                }
                asks.clear();
                asks.push(async move { (groups, soap::sleepers(&sonos.http, soap).await) });
            }
            Some((groups, sleepers)) = asks.next() => {
                match sleepers {
                    Ok(sleepers) => asleep = sleepers,
                    Err(error) => tracing::debug!(%error, "it doesn't say who's asleep"),
                }
                // Nobody listens if this is the last one
                let _ = monitor.bus.send(directory(&me.id, &groups, &asleep));
            }
            () = &mut closed => bail!("it hung up"),
            Ok(()) = url.changed() => next_beat = next_beat.min(last_beat + HEARTBEAT_MIN),
            () = sleep_until(next_beat), if beats.is_empty() => {
                (last_beat, next_beat) = (Instant::now(), Instant::now() + HEARTBEAT);
                let me = connection.player(&me.id);
                beats.push(async move { timeout(HEARTBEAT_ANSWER, me.get_volume()).await });
            }
            Some(answer) = beats.next() => {
                answer.context("it didn't answer a heartbeat")?.context("heartbeat")?;
                let took = last_beat.elapsed();
                tracing::debug!(latency_ms = took.as_millis() as u64, "it answered a heartbeat");
                lock(contact).heartbeat = Some((Instant::now(), took));
            }
        }
    }
}

fn directory(sent_from: &PlayerId, groups: &Groups, asleep: &[soap::Sleeper]) -> Directory {
    let asleep = asleep.iter();
    let asleep = asleep.map(|one| (one.id.clone(), Presence::Asleep(one.clone())));
    let online = groups.players.iter();
    let online = online.map(|one| (one.id.clone(), Presence::Online(Address::of(one))));
    Directory {
        sent_from: sent_from.clone(),
        // It may have woken up while we asked
        speakers: asleep.chain(online).collect(),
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

/// Reports what a speaker says, across connections.
async fn listen(
    monitor: &Monitor<'_>,
    me: &Address,
    mut heard: mpsc::Receiver<sinuous_client::Event>,
) -> Infallible {
    let sonos = monitor.sonos;
    let id = player_id(&me.id);
    let mut leader = None;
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
            Some(event) = heard.recv() => {
                tracing::trace!(?event, "heard");
                if let EventPayload::PlayerVolume(volume) = &event.payload
                    && event.player_id.as_ref() == Some(&me.id)
                {
                    let volume = Volume { level: volume.volume, muted: volume.muted };
                    tracing::debug!(volume = volume.level, muted = volume.muted, "the volume changed");
                    monitor.send(Event::Volume(id.clone(), volume)).await;
                }
                if let EventPayload::BatteryStatus(battery) = &event.payload
                    && event.player_id.as_ref() == Some(&me.id)
                {
                    let battery = Battery {
                        percent: battery.battery_percentage.round().clamp(0.0, 100.0) as u8,
                        charging: battery.charging_state == ChargingState::Charging,
                    };
                    tracing::debug!(battery.percent, battery.charging, "its battery");
                    monitor.send(Event::Battery(id.clone(), battery)).await;
                }
                if let EventPayload::Groups(groups) = &event.payload
                    && let Some(itself) = Itself::of(groups, &me.id)
                {
                    Span::current().record("speaker", &itself.player.name);
                    let now = Some(itself.group.coordinator_id.clone());
                    if now != leader {
                        let name = itself.leader.map(|leader| &leader.name);
                        let leads = itself.leads().is_some();
                        let message = match leader {
                            None => "found a speaker",
                            Some(_) => "it has another leader",
                        };
                        tracing::info!(leads, leader = name, "{message}");
                        leader = now;
                    }
                    let found = itself.found();
                    monitor.show(|shown| drop(shown.insert(me.id.clone(), found))).await;
                    let leads = itself.leads().cloned();
                    if leads != group_id {
                        // It keeps its queue when others join or leave
                        let queue = group.queue.take().filter(|_| leads.is_some());
                        let read_at = group.read_at;
                        group = Heard { queue, read_at, ..Heard::default() };
                        group_id = leads;
                    }
                    continue;
                }
                if group_id.is_none() || event.group_id != group_id {
                    continue;
                }
                match event.payload {
                    EventPayload::GroupVolume(volume) => {
                        monitor.send(Event::GroupVolume(id.clone(), volume.volume)).await;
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
            monitor.send(Event::NowPlaying(id.clone(), now)).await;
        }
        // Without this, we don't know which queue is the newest
        if group.playback.is_some() {
            let entries = group.queue.as_ref().map(|queue| queue.entries.clone());
            let queue = player::Queue {
                entries: entries.unwrap_or_default(),
                state: group.queue_state(),
            };
            monitor.send(Event::Queue(id.clone(), queue)).await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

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
