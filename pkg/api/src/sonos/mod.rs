//! Sonos speakers, over the local network.
//!
//! Every speaker answers for itself, except that a group's queue, and what it plays, are up to its
//! leader. Any speaker can say who is in which group, so we ask before every command.

mod discovery;
#[cfg(test)]
pub mod fake;
mod soap;
#[cfg(test)]
mod tests;

use crate::env::Env;
use crate::error::{Error, Result};
use crate::player::{
    Action, ActionKind, Grouping, MediaPlayer, Place, PlayState, Player, PlayerId, QueueEntry,
    QueueItem, Source, Status,
};
use anyhow::Context;
use async_trait::async_trait;
use futures_util::future::join_all;
use roxmltree::Document;
use soap::{Answer, Client, Service};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

const KIND: &str = "sonos";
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
    /// Whether to look on the network.
    search: bool,
    /// One speaker, for where looking doesn't work.
    host: Option<SocketAddr>,
    media_url: MediaUrl,
    /// Where the speakers are, the last we heard. The first is the one that said so.
    known: Mutex<Vec<SocketAddr>>,
    /// Only one queue is filled at a time, or two people's music would mix.
    filling: tokio::sync::Mutex<()>,
    /// When we last changed the volume of a group, by its leader.
    dragged: Mutex<HashMap<String, Instant>>,
}

/// Where speakers get the music from. They can't open `localhost`.
enum MediaUrl {
    Fixed(String),
    /// This computer's address, as far as the speaker is concerned, and this port.
    Port(u16),
}

struct Speaker {
    /// Its UUID.
    id: String,
    name: String,
    leader: String,
    address: SocketAddr,
}

impl Speaker {
    fn is_leader(&self) -> bool {
        self.id == self.leader
    }
}

impl Sonos {
    /// Doesn't touch the network.
    pub fn new(env: &Env) -> anyhow::Result<Self> {
        let host = env.sonos_host.as_ref().map(|host| {
            let with_port = host.parse().ok();
            let without = || Some(SocketAddr::new(host.parse::<IpAddr>().ok()?, PORT));
            with_port
                .or_else(without)
                .context("SONOS_HOST isn't an IP address")
        });
        let media_url = match &env.media_url {
            Some(url) => MediaUrl::Fixed(url.trim_end_matches('/').into()),
            None => MediaUrl::Port(env.public_port.unwrap_or(env.listen.port())),
        };
        Ok(Self {
            client: Client::new(),
            search: env.sonos_discovery,
            host: host.transpose()?,
            media_url,
            known: Mutex::default(),
            filling: tokio::sync::Mutex::default(),
            dragged: Mutex::default(),
        })
    }

    fn known(&self) -> Vec<SocketAddr> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.clone()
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
            *self.known.lock().unwrap_or_else(PoisonError::into_inner) = known;
            return Ok(house);
        }
        Err(Error::PlayerGone)
    }

    async fn speaker(&self, id: &PlayerId) -> Result<Speaker> {
        let id = id.of_kind(KIND).ok_or(Error::NotFound("player"))?;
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
        let base = self.media_url.to(leader.address).await?;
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

    /// Some of the queue, and how long all of it is.
    async fn queue_page(
        &self,
        leader: &Speaker,
        from: usize,
        limit: usize,
    ) -> Result<(Vec<QueueEntry>, usize)> {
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
        let page = soap::descriptions(answer.get("Result").unwrap_or_default());
        Ok((page, answer.number("TotalMatches").unwrap_or(0)))
    }

    async fn volume(&self, speaker: &Speaker) -> Result<(u8, bool)> {
        let get = async |action| {
            let args = [("Channel", "Master")];
            self.client
                .call(speaker.address, Service::RenderingControl, action, &args)
                .await
        };
        let (volume, mute) = tokio::try_join!(get("GetVolume"), get("GetMute"))?;
        let volume = volume.number("CurrentVolume").unwrap_or(0).min(100);
        Ok((volume as u8, mute.get("CurrentMute") == Some("1")))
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

impl MediaUrl {
    async fn to(&self, speaker: SocketAddr) -> Result<String> {
        match self {
            Self::Fixed(url) => Ok(url.clone()),
            Self::Port(port) => {
                // Sends nothing, but finds out which of our addresses would
                let socket = UdpSocket::bind(("0.0.0.0", 0)).await?;
                socket.connect(speaker).await?;
                let ip = socket.local_addr()?.ip();
                Ok(format!("http://{ip}:{port}"))
            }
        }
    }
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
    fn kind(&self) -> &'static str {
        KIND
    }

    async fn discover(&self) -> Result<()> {
        let mut ask: Vec<_> = if self.search {
            discovery::search().await?.into_iter().collect()
        } else {
            Vec::new()
        };
        ask.extend(self.known());
        ask.extend(self.host);
        match self.house(&ask).await {
            Ok(house) => tracing::info!("found {} Sonos speakers", house.len()),
            Err(_) if self.search => tracing::warn!(
                "found no Sonos speakers. If there are any, a firewall or a container's network may \
                 keep their answers out: set SONOS_HOST to the address of one"
            ),
            Err(_) => {}
        }
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Player>> {
        let known = self.known();
        if known.is_empty() {
            return Ok(Vec::new());
        }
        let house = self.house(&known).await?;
        let players = house.iter().map(async |speaker| {
            let volume = self.volume(speaker).await.ok();
            Player {
                id: PlayerId::new(KIND, &speaker.id),
                name: speaker.name.clone(),
                grouped_to: (!speaker.is_leader()).then(|| PlayerId::new(KIND, &speaker.leader)),
                volume: volume.map(|(volume, _)| volume),
                muted: volume.is_some_and(|(_, muted)| muted),
            }
        });
        Ok(join_all(players).await)
    }

    async fn status(&self, leader: &PlayerId) -> Result<Status> {
        let leader = self.leader(leader).await?;
        let group_volume = async {
            let service = Service::GroupRenderingControl;
            let answer = self
                .client
                .call(leader.address, service, "GetGroupVolume", &[])
                .await;
            Ok(answer.ok())
        };
        let (transport, position, media, actions, volume) = tokio::try_join!(
            self.transport(&leader, "GetTransportInfo", &[]),
            self.transport(&leader, "GetPositionInfo", &[]),
            self.transport(&leader, "GetMediaInfo", &[]),
            self.transport(&leader, "GetCurrentTransportActions", &[]),
            group_volume,
        )?;
        let source = match media.get("CurrentURI") {
            Some(uri) if uri.starts_with(QUEUE) => Source::Queue,
            Some(uri) if uri.starts_with("x-sonos-htastream:") => Source::Tv,
            Some(_) => Source::Other,
            None => Source::Nothing,
        };
        let number = position.number("Track").unwrap_or(0);
        let in_queue = source == Source::Queue;
        let about = |answer: &Answer, name| {
            let about = answer.get(name).map(soap::descriptions);
            about.and_then(|all| all.into_iter().next())
        };
        let current = match source {
            Source::Nothing => None,
            Source::Queue if number == 0 => None,
            _ => {
                let mut entry = about(&position, "TrackMetaData").unwrap_or_default();
                // Where a station has its name
                if let Some(whole) = about(&media, "CurrentURIMetaData") {
                    entry.album = entry.album.or(whole.title.clone());
                    entry.title = entry.title.or(whole.title);
                }
                entry.url = position.get("TrackURI").unwrap_or_default().into();
                let duration = position.get("TrackDuration").and_then(soap::parse_time);
                entry.duration_ms = duration.filter(|ms| *ms > 0);
                Some(entry)
            }
        };
        let can = actions.get("Actions").unwrap_or_default();
        Ok(Status {
            state: match transport.get("CurrentTransportState") {
                Some("PLAYING") => PlayState::Playing,
                Some("PAUSED_PLAYBACK") => PlayState::Paused,
                Some("TRANSITIONING") => PlayState::Loading,
                _ => PlayState::Stopped,
            },
            source,
            index: (in_queue && current.is_some()).then(|| number - 1),
            current,
            position_ms: position.get("RelTime").and_then(soap::parse_time),
            can: can.split(',').filter_map(action_kind).collect(),
            group_volume: volume
                .and_then(|volume| volume.number("CurrentVolume"))
                .map(|volume| volume.min(100) as u8),
        })
    }

    async fn queue(&self, leader: &PlayerId) -> Result<Vec<QueueEntry>> {
        let leader = self.leader(leader).await?;
        let mut all = Vec::new();
        loop {
            let (page, total) = self.queue_page(&leader, all.len(), PAGE).await?;
            let done = page.is_empty();
            all.extend(page);
            if done || all.len() >= total {
                return Ok(all);
            }
        }
    }

    async fn play(&self, leader: &PlayerId, items: &[QueueItem], start_at: usize) -> Result<()> {
        let _filling = self.filling.lock().await;
        let leader = self.leader(leader).await?;
        self.replace_queue(&leader, items, start_at).await
    }

    async fn enqueue(&self, leader: &PlayerId, items: &[QueueItem], place: Place) -> Result<()> {
        let _filling = self.filling.lock().await;
        let status = self.status(leader).await?;
        let leader = self.leader(leader).await?;
        let playing = matches!(status.state, PlayState::Playing | PlayState::Loading);
        if playing && status.source != Source::Queue {
            return Err(Error::PlayerHasNoQueue);
        }
        let (_, length) = self.queue_page(&leader, 0, 1).await?;
        if length == 0 {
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
        let speaker = self.speaker(player).await?;
        let muted = if muted { "1" } else { "0" };
        let args = [("Channel", "Master"), ("DesiredMute", muted)];
        let service = Service::RenderingControl;
        self.client
            .call(speaker.address, service, "SetMute", &args)
            .await?;
        Ok(())
    }

    fn grouping(&self) -> Option<&dyn Grouping> {
        Some(self)
    }
}

#[async_trait]
impl Grouping for Sonos {
    async fn join(&self, player: &PlayerId, leader: &PlayerId) -> Result<()> {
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
