//! Sonos speakers, over the local network.
//!
//! Every speaker answers for itself, except that a group's queue, and what it plays, are up to its
//! leader. Any speaker can say who is in which group, so we ask before every command.

mod discovery;
#[cfg(test)]
pub mod fake;
mod monitor;
mod soap;
mod subscription;
#[cfg(test)]
mod tests;

use crate::args::Args;
use crate::config::{self, ApiHost, ApiPort, SonosEnabled};
use crate::db::AppDb;
use crate::error::{Error, Result};
use crate::player::{
    Action, ActionKind, Event, MediaPlayer, Place, PlayState, PlayerIcon, PlayerId, QueueEntry,
    QueueItem, Source, Status, Volume,
};
use anyhow::Context;
use async_trait::async_trait;
use monitor::{Look, Poke};
use roxmltree::Document;
use soap::{Answer, Client, Service};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU16;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use subscription::Callbacks;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const PROTOCOL_ID: &str = "sonos";
const PORT: u16 = 1400;
/// The most that a speaker adds to its queue in one go.
const BATCH: usize = 16;
/// The most of its queue that a speaker says in one go.
const PAGE: usize = 100;
/// Changes to a group's volume that are closer together than this are one drag of a slider.
const DRAG: Duration = Duration::from_secs(3);

/// Begins the address of a speaker's own queue.
const QUEUE: &str = "x-rincon-queue:";

pub struct Sonos {
    client: Client,
    settings: Arc<AppDb>,
    /// Where they reach us, unless a setting says otherwise.
    port: u16,
    /// Where the speakers are, the last we heard. The first is the one that said so.
    known: Mutex<Vec<SocketAddr>>,
    /// Only one queue is filled at a time, or two people's music would mix.
    filling: tokio::sync::Mutex<()>,
    /// When we last changed the volume of a group, by its leader.
    dragged: Mutex<HashMap<String, Instant>>,
    /// Tells the monitor that a command changed something.
    poke: Poke,
    /// Where the speakers' events go.
    callbacks: Callbacks,
}

#[derive(PartialEq, Eq)]
struct Speaker {
    /// Its UUID.
    id: String,
    name: String,
    leader: String,
    address: SocketAddr,
}

/// What a leader plays, in its own words.
struct Playing {
    state: String,
    uri: String,
    about: String,
    can: String,
}

impl Playing {
    /// None if the event doesn't have all of it.
    fn from_event(event: &Answer) -> Option<Self> {
        let text = |name| {
            let value = event.get(name).unwrap_or_default().to_string();
            event.has(name).then_some(value)
        };
        Some(Self {
            state: text("TransportState")?,
            uri: text("AVTransportURI")?,
            about: text("AVTransportURIMetaData")?,
            can: text("CurrentTransportActions")?,
        })
    }
}

/// Some of a queue.
struct QueuePage {
    entries: Vec<QueueEntry>,
    /// How long all of it is.
    total: usize,
    /// Changes when the queue does.
    version: Option<String>,
}

impl Speaker {
    fn is_leader(&self) -> bool {
        self.id == self.leader
    }
}

impl Sonos {
    /// Doesn't touch the network.
    pub fn new(args: &Args, settings: Arc<AppDb>) -> Self {
        Self {
            client: Client::new(),
            settings,
            port: args.public_port(),
            known: Mutex::default(),
            filling: tokio::sync::Mutex::default(),
            dragged: Mutex::default(),
            poke: Poke::default(),
            callbacks: Callbacks::default(),
        }
    }

    fn known(&self) -> Vec<SocketAddr> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.clone()
    }

    fn set_known(&self, known: Vec<SocketAddr>) {
        *self.known.lock().unwrap_or_else(PoisonError::into_inner) = known;
    }

    /// Who is where, and in which group. Asks one speaker after another until one answers.
    async fn house(&self, ask: &[SocketAddr]) -> Result<Vec<Speaker>> {
        for address in ask {
            let answer = self
                .client
                .call(
                    *address,
                    Service::ZoneGroupTopology,
                    "GetZoneGroupState",
                    &[],
                )
                .await;
            let Ok(answer) = answer else { continue };
            let house = parse_house(answer.get("ZoneGroupState").unwrap_or_default())
                .with_context(|| format!("the groups, from {address}"))?;
            let mut known: Vec<_> = house.iter().map(|speaker| speaker.address).collect();
            known.sort_by_key(|other| other != address);
            self.set_known(known);
            return Ok(house);
        }
        Err(Error::PlayerGone)
    }

    /// Where this speaker reaches our server.
    async fn server_url(&self, speaker: SocketAddr) -> Result<String> {
        let txn = self.settings.read().await?;
        let host: ApiHost = config::read(&txn).await?;
        let ApiPort(port) = config::read(&txn).await?;
        let port = port.map_or(self.port, NonZeroU16::get);
        let host = match host.get() {
            Some(host) => host.to_string(),
            None => {
                // Sends nothing, but finds out which of our addresses would
                let socket = UdpSocket::bind(("0.0.0.0", 0)).await?;
                socket.connect(speaker).await?;
                socket.local_addr()?.ip().to_string()
            }
        };
        Ok(format!("http://{host}:{port}"))
    }

    async fn speaker(&self, id: &PlayerId) -> Result<Speaker> {
        let id = id
            .of_protocol(PROTOCOL_ID)
            .ok_or(Error::NotFound("player"))?;
        let known = self.known();
        if known.is_empty() {
            return Err(Error::NotFound("player"));
        }
        let house = self.house(&known).await?;
        let found = house.into_iter().find(|speaker| speaker.id == id);
        found.ok_or(Error::NotFound("player"))
    }

    async fn leader(&self, id: &PlayerId) -> Result<Speaker> {
        let speaker = self.speaker(id).await?;
        if speaker.is_leader() {
            Ok(speaker)
        } else {
            Err(Error::NotLeader)
        }
    }

    async fn transport(
        &self,
        speaker: &Speaker,
        action: &str,
        args: &[(&str, &str)],
    ) -> Result<Answer> {
        let service = Service::AvTransport;
        self.client
            .call(speaker.address, service, action, args)
            .await
    }

    async fn play_from_queue(&self, leader: &Speaker) -> Result<()> {
        let queue = format!("{QUEUE}{}#0", leader.id);
        let args = [("CurrentURI", queue.as_str()), ("CurrentURIMetaData", "")];
        self.transport(leader, "SetAVTransportURI", &args).await?;
        Ok(())
    }

    async fn seek(&self, leader: &Speaker, unit: &str, target: &str) -> Result<()> {
        let args = [("Unit", unit), ("Target", target)];
        self.transport(leader, "Seek", &args).await?;
        Ok(())
    }

    async fn start(&self, leader: &Speaker) -> Result<()> {
        self.transport(leader, "Play", &[("Speed", "1")]).await?;
        Ok(())
    }

    /// Adds up to 16. `at` counts from 1, and 0 is the end.
    async fn add(&self, leader: &Speaker, items: &[QueueItem], at: usize) -> Result<()> {
        let base = self.server_url(leader.address).await?;
        let urls: Vec<_> = items
            .iter()
            .map(|item| format!("{base}{}", item.path))
            .collect();
        let about: Vec<_> = items
            .iter()
            .zip(&urls)
            .map(|(item, url)| soap::describe(item, url))
            .collect();
        let args = [
            ("UpdateID", "0"),
            ("NumberOfURIs", &items.len().to_string()),
            ("EnqueuedURIs", &urls.join(" ")),
            ("EnqueuedURIsMetaData", &about.join(" ")),
            ("ContainerURI", ""),
            ("ContainerMetaData", ""),
            ("DesiredFirstTrackNumberEnqueued", &at.to_string()),
            ("EnqueueAsNext", "0"),
        ];
        self.transport(leader, "AddMultipleURIsToQueue", &args)
            .await?;
        Ok(())
    }

    /// Whoever calls this holds `filling`.
    async fn replace_queue(
        &self,
        leader: &Speaker,
        items: &[QueueItem],
        start_at: usize,
    ) -> Result<()> {
        self.transport(leader, "RemoveAllTracksFromQueue", &[])
            .await?;
        let mut added = 0;
        for batch in items.chunks(BATCH) {
            self.add(leader, batch, 0).await?;
            let has_start = (added..added + batch.len()).contains(&start_at);
            added += batch.len();
            // The rest can wait: a composer's work can take a while
            if has_start {
                self.play_from_queue(leader).await?;
                // Somebody may have left it on shuffle, which would ruin a symphony
                self.transport(leader, "SetPlayMode", &[("NewPlayMode", "NORMAL")])
                    .await?;
                if start_at > 0 {
                    let number = (start_at + 1).to_string();
                    self.seek(leader, "TRACK_NR", &number).await?;
                }
                self.start(leader).await?;
            }
        }
        Ok(())
    }

    async fn queue_page(&self, leader: &Speaker, from: usize, limit: usize) -> Result<QueuePage> {
        let args = [
            ("ObjectID", "Q:0"),
            ("BrowseFlag", "BrowseDirectChildren"),
            ("Filter", "*"),
            ("StartingIndex", &from.to_string()),
            ("RequestedCount", &limit.to_string()),
            ("SortCriteria", ""),
        ];
        let service = Service::ContentDirectory;
        let answer = self
            .client
            .call(leader.address, service, "Browse", &args)
            .await?;
        Ok(QueuePage {
            entries: soap::descriptions(answer.get("Result").unwrap_or_default()),
            total: answer.number("TotalMatches").unwrap_or(0),
            version: answer.get("UpdateID").map(String::from),
        })
    }

    async fn volume(&self, speaker: &Speaker) -> Result<Volume> {
        let get = async |action| {
            let args = [("Channel", "Master")];
            self.client
                .call(speaker.address, Service::RenderingControl, action, &args)
                .await
        };
        let (volume, mute) = tokio::try_join!(get("GetVolume"), get("GetMute"))?;
        let volume = volume.number("CurrentVolume").unwrap_or(0).min(100);
        Ok(Volume {
            level: volume as u8,
            muted: mute.get("CurrentMute") == Some("1"),
        })
    }

    async fn group_volume(&self, leader: &Speaker) -> Result<u8> {
        let service = Service::GroupRenderingControl;
        let answer = self
            .client
            .call(leader.address, service, "GetGroupVolume", &[])
            .await?;
        Ok(answer.number("CurrentVolume").unwrap_or(0).min(100) as u8)
    }

    async fn playing(&self, leader: &Speaker) -> Result<Playing> {
        let (transport, media, actions) = tokio::try_join!(
            self.transport(leader, "GetTransportInfo", &[]),
            self.transport(leader, "GetMediaInfo", &[]),
            self.transport(leader, "GetCurrentTransportActions", &[]),
        )?;
        let text = |answer: &Answer, name| answer.get(name).unwrap_or_default().to_string();
        Ok(Playing {
            state: text(&transport, "CurrentTransportState"),
            uri: text(&media, "CurrentURI"),
            about: text(&media, "CurrentURIMetaData"),
            can: text(&actions, "Actions"),
        })
    }

    async fn status(&self, leader: &Speaker) -> Result<Status> {
        let position = self.transport(leader, "GetPositionInfo", &[]);
        let (playing, position) = tokio::try_join!(self.playing(leader), position)?;
        Ok(status(&playing, &position))
    }

    /// The same, if an event already said most of it.
    async fn status_after(&self, leader: &Speaker, event: &Answer) -> Result<Status> {
        let Some(playing) = Playing::from_event(event) else {
            return self.status(leader).await;
        };
        let position = self.transport(leader, "GetPositionInfo", &[]).await?;
        Ok(status(&playing, &position))
    }

    async fn queue(&self, leader: &Speaker) -> Result<Vec<QueueEntry>> {
        let mut all = Vec::new();
        loop {
            let page = self.queue_page(leader, all.len(), PAGE).await?;
            let done = page.entries.is_empty();
            all.extend(page.entries);
            if done || all.len() >= page.total {
                return Ok(all);
            }
        }
    }

    /// Whether the speaker should first remember how loud each room is, relative to the others.
    /// Only as a drag begins: otherwise, dragging to 0 and back would make them all the same.
    fn begins_drag(&self, leader: &Speaker) -> bool {
        let mut dragged = self.dragged.lock().unwrap_or_else(PoisonError::into_inner);
        let last = dragged.insert(leader.id.clone(), Instant::now());
        last.is_none_or(|last| last.elapsed() > DRAG)
    }

    /// The rooms compare differently now, so the next change of a group's volume is a new drag.
    fn end_drags(&self) {
        let mut dragged = self.dragged.lock().unwrap_or_else(PoisonError::into_inner);
        dragged.clear();
    }
}

fn status(playing: &Playing, position: &Answer) -> Status {
    let source = match playing.uri.as_str() {
        uri if uri.starts_with(QUEUE) => Source::Queue,
        uri if uri.starts_with("x-sonos-htastream:") => Source::Tv,
        "" => Source::Nothing,
        _ => Source::Other,
    };
    let number = position.number("Track").unwrap_or(0);
    let in_queue = source == Source::Queue;
    let first = |xml: &str| soap::descriptions(xml).into_iter().next();
    let current = match source {
        Source::Nothing => None,
        Source::Queue if number == 0 => None,
        _ => {
            let mut entry = position
                .get("TrackMetaData")
                .and_then(first)
                .unwrap_or_default();
            // Where a station has its name
            if let Some(whole) = first(&playing.about) {
                entry.album = entry.album.or(whole.title.clone());
                entry.title = entry.title.or(whole.title);
            }
            entry.url = position.get("TrackURI").unwrap_or_default().into();
            let duration = position.get("TrackDuration").and_then(soap::parse_time);
            entry.duration_ms = duration.filter(|ms| *ms > 0);
            Some(entry)
        }
    };
    Status {
        state: match playing.state.as_str() {
            "PLAYING" => PlayState::Playing,
            "PAUSED_PLAYBACK" => PlayState::Paused,
            "TRANSITIONING" => PlayState::Loading,
            _ => PlayState::Stopped,
        },
        source,
        index: (in_queue && current.is_some()).then(|| number - 1),
        current,
        position_ms: position.get("RelTime").and_then(soap::parse_time),
        can: playing.can.split(',').filter_map(action_kind).collect(),
    }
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

/// Of a speaker, with or without its port.
pub fn parse_address(address: &str) -> Option<SocketAddr> {
    let with_port = address.parse().ok();
    with_port.or_else(|| Some(SocketAddr::new(address.parse::<IpAddr>().ok()?, PORT)))
}

fn parse_house(xml: &str) -> anyhow::Result<Vec<Speaker>> {
    let document = Document::parse(xml)?;
    let members = document.descendants().filter(|node| {
        // The second speaker of a stereo pair is there too, but it isn't a room of its own
        node.has_tag_name("ZoneGroupMember") && node.attribute("Invisible") != Some("1")
    });
    let speakers = members.filter_map(|member| {
        Some(Speaker {
            id: member.attribute("UUID")?.into(),
            name: member.attribute("ZoneName")?.into(),
            leader: member.parent()?.attribute("Coordinator")?.into(),
            address: discovery::address(member.attribute("Location")?)?,
        })
    });
    Ok(speakers.collect())
}

#[async_trait]
impl MediaPlayer for Sonos {
    fn protocol_id(&self) -> &'static str {
        PROTOCOL_ID
    }

    fn name(&self) -> &'static str {
        "Sonos"
    }

    async fn enabled(&self) -> Result<bool> {
        let txn = self.settings.read().await?;
        let SonosEnabled(enabled) = config::read(&txn).await?;
        Ok(enabled)
    }

    async fn monitor(&self, events: mpsc::Sender<Event>, stop: CancellationToken) -> Result<()> {
        monitor::run(self, &events, &stop).await
    }

    fn callback(&self, token: &str, body: String) -> Result<()> {
        self.callbacks.pass_on(token, body)
    }

    async fn play(&self, leader: &PlayerId, items: &[QueueItem], start_at: usize) -> Result<()> {
        let _poke = self.poke.after(Look::Everything);
        let _filling = self.filling.lock().await;
        let leader = self.leader(leader).await?;
        self.replace_queue(&leader, items, start_at).await
    }

    async fn enqueue(&self, leader: &PlayerId, items: &[QueueItem], place: Place) -> Result<()> {
        let _poke = self.poke.after(Look::Everything);
        let _filling = self.filling.lock().await;
        let leader = self.leader(leader).await?;
        let status = self.status(&leader).await?;
        let playing = matches!(status.state, PlayState::Playing | PlayState::Loading);
        if playing && status.source != Source::Queue {
            return Err(Error::PlayerHasNoQueue);
        }
        if self.queue_page(&leader, 0, 1).await?.total == 0 {
            return self.replace_queue(&leader, items, 0).await;
        }
        for (n, batch) in items.chunks(BATCH).enumerate() {
            let at = match place {
                // What's playing is number `index + 1`
                Place::Next => status.index.map_or(0, |index| index + 1) + n * BATCH + 1,
                Place::Last => 0,
            };
            self.add(&leader, batch, at).await?;
        }
        Ok(())
    }

    async fn control(&self, leader: &PlayerId, action: Action) -> Result<()> {
        let _poke = self.poke.after(Look::Everything);
        let leader = self.leader(leader).await?;
        let simple = match action {
            Action::Play => return self.start(&leader).await,
            Action::Seek { position_ms } => {
                let time = soap::format_time(position_ms);
                return self.seek(&leader, "REL_TIME", &time).await;
            }
            Action::Jump { index } => {
                // It may have been playing something else
                self.play_from_queue(&leader).await?;
                let number = index.saturating_add(1).to_string();
                self.seek(&leader, "TRACK_NR", &number).await?;
                return self.start(&leader).await;
            }
            Action::Pause => "Pause",
            Action::Stop => "Stop",
            Action::Next => "Next",
            Action::Previous => "Previous",
        };
        self.transport(&leader, simple, &[]).await?;
        Ok(())
    }

    async fn set_group_volume(&self, leader: &PlayerId, volume: u8) -> Result<()> {
        let _poke = self.poke.after(Look::Volumes);
        let leader = self.leader(leader).await?;
        let service = Service::GroupRenderingControl;
        if self.begins_drag(&leader) {
            self.client
                .call(leader.address, service, "SnapshotGroupVolume", &[])
                .await?;
        }
        let args = [("DesiredVolume", &*volume.to_string())];
        self.client
            .call(leader.address, service, "SetGroupVolume", &args)
            .await?;
        Ok(())
    }

    async fn set_volume(&self, player: &PlayerId, volume: u8) -> Result<()> {
        let _poke = self.poke.after(Look::Volumes);
        let speaker = self.speaker(player).await?;
        let args = [
            ("Channel", "Master"),
            ("DesiredVolume", &volume.to_string()),
        ];
        let service = Service::RenderingControl;
        self.client
            .call(speaker.address, service, "SetVolume", &args)
            .await?;
        self.end_drags();
        Ok(())
    }

    async fn set_muted(&self, player: &PlayerId, muted: bool) -> Result<()> {
        let _poke = self.poke.after(Look::Volumes);
        let speaker = self.speaker(player).await?;
        let muted = if muted { "1" } else { "0" };
        let args = [("Channel", "Master"), ("DesiredMute", muted)];
        let service = Service::RenderingControl;
        self.client
            .call(speaker.address, service, "SetMute", &args)
            .await?;
        Ok(())
    }

    async fn join(&self, player: &PlayerId, leader: &PlayerId) -> Result<()> {
        let _poke = self.poke.after(Look::Everything);
        let (speaker, leader) = tokio::try_join!(self.speaker(player), self.speaker(leader))?;
        if !leader.is_leader() {
            return Err(Error::NotLeader);
        }
        if speaker.id == leader.id {
            return Err(Error::Invalid("A player can't join itself"));
        }
        if speaker.leader == leader.id {
            return Ok(());
        }
        let uri = format!("x-rincon:{}", leader.id);
        let args = [("CurrentURI", uri.as_str()), ("CurrentURIMetaData", "")];
        self.transport(&speaker, "SetAVTransportURI", &args).await?;
        Ok(())
    }

    async fn leave(&self, player: &PlayerId) -> Result<()> {
        let _poke = self.poke.after(Look::Everything);
        let speaker = self.speaker(player).await?;
        self.transport(&speaker, "BecomeCoordinatorOfStandaloneGroup", &[])
            .await?;
        Ok(())
    }
}

fn action_kind(name: &str) -> Option<ActionKind> {
    match name.trim() {
        "Play" => Some(ActionKind::Play),
        "Pause" => Some(ActionKind::Pause),
        "Stop" => Some(ActionKind::Stop),
        "Next" => Some(ActionKind::Next),
        "Previous" => Some(ActionKind::Previous),
        "X_DLNA_SeekTime" => Some(ActionKind::Seek),
        "X_DLNA_SeekTrackNr" => Some(ActionKind::Jump),
        _ => None,
    }
}
