//! Sonos speakers, over the local network.
//!
//! There's one connection to each speaker, and speakers send what happens over that. Once it's closed, they
//! forget us. So there's nothing to renew, and nothing to leave behind. Each belongs to the speaker's task in
//! `monitor`, and closes when that ends. Sonos doesn't document this API.
//!
//! What it can't do goes through `soap`: a queue, and who plays with whom.

#[cfg(test)]
pub mod fake;
mod monitor;
mod soap;
#[cfg(test)]
mod tests;
mod wake;

use crate::args::Args;
use crate::config::{self, ApiHost, ApiPort, SonosEnabled};
use crate::db::AppDb;
use crate::error::{Error, Result};
use crate::player::{Action, Event, Place, PlayerId, PlayerProtocol, QueueEntry, QueueItem};
use async_trait::async_trait;
use monitor::Identity;
use reqwest::Url;
use sinuous_client::playback::{PlaybackState, PlaybackStatus};
use sinuous_client::{ConnectOptions, Connection, GroupHandle, Household, PlayerHandle};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU16;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, Span};

const PROTOCOL_ID: &str = "sonos";
const PORT: u16 = 1400;
/// The most that a speaker adds to its queue in one go.
const BATCH: usize = 16;
/// The most of its queue that a speaker says in one go.
const PAGE: usize = 100;
/// Between two pages. Asked for a long queue all at once, a speaker can stop answering anyone.
const BREATH: Duration = Duration::from_millis(100);
const NO_PLAYER: Error = Error::NotFound("player");

pub struct Sonos {
    http: reqwest::Client,
    settings: Arc<AppDb>,
    /// Where they reach us, unless a setting says otherwise.
    port: u16,
    /// Knows who there is. Only while the monitor runs, so nothing can be sent when it doesn't.
    household: Mutex<Option<Household>>,
    /// The connections of the speakers' tasks, for commands.
    open: Mutex<HashMap<sinuous_client::PlayerId, Connection>>,
    /// Where the speakers were, the last we heard.
    known: Mutex<Vec<Url>>,
    /// Only one queue is filled at a time, or two people's music would mix.
    filling: tokio::sync::Mutex<()>,
    /// Only one queue is read at a time, to go easy on the speakers and their network.
    reading: tokio::sync::Mutex<()>,
}

/// A speaker that led its group a moment ago.
struct Leader {
    id: String,
    soap: Url,
    status: PlaybackStatus,
}

/// All of a queue, or its beginning.
struct Queue {
    entries: Arc<Vec<QueueEntry>>,
    /// How long all of it is.
    total: usize,
    /// Changes when the queue does.
    version: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl From<sinuous_client::Error> for Error {
    fn from(error: sinuous_client::Error) -> Self {
        use sinuous_client::Error as Theirs;
        tracing::warn!(%error, "the speaker didn't do it");
        match error {
            Theirs::Connect(_) | Theirs::ConnectionClosed | Theirs::Timeout => Self::PlayerGone,
            Theirs::Api(_) => Self::PlayerRefused,
            Theirs::GroupCoordinatorChanged(_) => Self::NotLeader,
            Theirs::UnknownGroup(_) | Theirs::UnknownPlayer(_) => NO_PLAYER,
            other => Self::Internal(other.into()),
        }
    }
}

fn options() -> ConnectOptions {
    ConnectOptions::default()
        .connect_timeout(Duration::from_secs(3))
        .request_timeout(Duration::from_secs(5))
}

/// Where the queue of a track is, from 1. None if it isn't from the speaker's own queue.
fn number_in_queue(status: &PlaybackStatus) -> Option<usize> {
    status.queue_version.as_ref()?;
    let number = status.item_id.as_ref()?.parse().ok();
    number.filter(|number| *number > 0)
}

impl Sonos {
    /// Doesn't touch the network.
    pub fn new(args: &Args, settings: Arc<AppDb>) -> Self {
        Self {
            http: soap::client(),
            settings,
            port: args.public_port(),
            household: Mutex::default(),
            open: Mutex::default(),
            known: Mutex::default(),
            filling: tokio::sync::Mutex::default(),
            reading: tokio::sync::Mutex::default(),
        }
    }

    /// Around a command to a speaker.
    fn span(&self, id: &PlayerId) -> Span {
        let topology = self.household().map(|household| household.topology());
        let known = topology.ok().and_then(|topology| {
            let id = id.of_protocol(PROTOCOL_ID)?;
            let speaker = topology.players.get(&sinuous_client::PlayerId::from(id))?;
            Some(Identity::of(speaker).span())
        });
        known.unwrap_or_else(|| tracing::info_span!("speaker", player_id = %id))
    }

    fn household(&self) -> Result<Household> {
        lock(&self.household).clone().ok_or(NO_PLAYER)
    }

    async fn speaker(&self, id: &PlayerId) -> Result<PlayerHandle> {
        let id = id.of_protocol(PROTOCOL_ID).ok_or(NO_PLAYER)?.into();
        Ok(self.connection(&id).await?.player(&id))
    }

    /// The group that it leads.
    async fn group(&self, leader: &PlayerId) -> Result<GroupHandle> {
        let id = leader.of_protocol(PROTOCOL_ID).ok_or(NO_PLAYER)?.into();
        let topology = self.household()?.topology();
        let group = topology.group_of(&id).ok_or(NO_PLAYER)?;
        if group.coordinator_id != id {
            return Err(Error::NotLeader);
        }
        Ok(self.connection(&id).await?.group(&group.id))
    }

    /// Its task's connection. While that has none, one only for this.
    async fn connection(&self, id: &sinuous_client::PlayerId) -> Result<Connection> {
        let topology = self.household()?.topology();
        let speaker = topology.players.get(id).ok_or(NO_PLAYER)?;
        let open = lock(&self.open).get(id).cloned();
        match open.filter(|connection| !connection.is_closed()) {
            Some(connection) => Ok(connection),
            None => Ok(Connection::connect_to(&speaker.websocket_url, options()).await?),
        }
    }

    /// For SOAP, which would tell a speaker that has just joined a group to leave it. So this asks the
    /// speaker itself whether it still leads.
    async fn leader(&self, id: &PlayerId) -> Result<Leader> {
        let status = self.group(id).await?.get_playback_status().await?;
        Ok(Leader {
            id: id.of_protocol(PROTOCOL_ID).ok_or(NO_PLAYER)?.into(),
            soap: self.soap_url(id)?,
            status,
        })
    }

    fn soap_url(&self, id: &PlayerId) -> Result<Url> {
        let id = id.of_protocol(PROTOCOL_ID).ok_or(NO_PLAYER)?;
        let topology = self.household()?.topology();
        let speaker = topology
            .players
            .get(&sinuous_client::PlayerId::from(id))
            .ok_or(NO_PLAYER)?;
        Ok(soap::url(&speaker.websocket_url))
    }

    /// Those that are asleep, as any of the others knows. None if nobody says.
    async fn sleepers(&self) -> Option<Vec<soap::Sleeper>> {
        let topology = self.household().ok()?.topology();
        for speaker in &topology.players {
            let url = soap::url(&speaker.websocket_url);
            match soap::sleepers(&self.http, &url).await {
                Ok(sleepers) => return Some(sleepers),
                Err(error) => {
                    let name = &speaker.name;
                    tracing::debug!(speaker = name, %error, "it doesn't say who's asleep");
                }
            }
        }
        None
    }

    /// Tells a speaker to do something. Once we stop following them, that includes the rest of a long
    /// queue.
    async fn tell(&self, speaker: &Url, action: &str, args: &[(&str, &str)]) -> Result<()> {
        self.household()?;
        let details = ["CurrentURI", "Target", "NumberOfURIs", "NewPlayMode"];
        let detail = args.iter().find(|(name, _)| details.contains(name));
        let detail = detail.map(|(_, value)| *value);
        tracing::info!(action, detail, "telling the speaker");
        soap::call(&self.http, speaker, action, args).await?;
        Ok(())
    }

    /// Where this speaker reaches our server.
    async fn server_url(&self, speaker: &Url) -> Result<String> {
        let txn = self.settings.read().await?;
        let host: ApiHost = config::read(&txn).await?;
        let ApiPort(port) = config::read(&txn).await?;
        let port = port.map_or(self.port, NonZeroU16::get);
        let host = match host.get() {
            Some(host) => host.to_string(),
            None => {
                // Sends nothing, but finds out which of our addresses would
                let socket = UdpSocket::bind(("0.0.0.0", 0)).await?;
                let speaker = speaker.host_str().unwrap_or_default();
                socket.connect((speaker, PORT)).await?;
                socket.local_addr()?.ip().to_string()
            }
        };
        Ok(format!("http://{host}:{port}"))
    }

    /// Adds up to 16. `at` counts from 1, and 0 is the end.
    async fn add(&self, leader: &Leader, items: &[QueueItem], at: usize) -> Result<()> {
        let base = self.server_url(&leader.soap).await?;
        let url = |item: &QueueItem| format!("{base}{}", item.path);
        let urls: Vec<_> = items.iter().map(url).collect();
        let about = items.iter().zip(&urls);
        let about: Vec<_> = about.map(|(item, url)| soap::describe(item, url)).collect();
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
        self.tell(&leader.soap, "AddMultipleURIsToQueue", &args)
            .await
    }

    /// Whoever calls this holds `filling`.
    async fn replace_queue(
        &self,
        leader: &Leader,
        items: &[QueueItem],
        start_at: usize,
    ) -> Result<()> {
        self.tell(&leader.soap, "RemoveAllTracksFromQueue", &[])
            .await?;
        let mut added = 0;
        for batch in items.chunks(BATCH) {
            self.add(leader, batch, 0).await?;
            let has_start = (added..added + batch.len()).contains(&start_at);
            added += batch.len();
            // The rest can wait: a composer's work can take a while
            if has_start {
                self.use_queue(leader).await?;
                // Somebody may have left it on shuffle, which would ruin a symphony
                self.tell(&leader.soap, "SetPlayMode", &[("NewPlayMode", "NORMAL")])
                    .await?;
                self.play_from(leader, start_at).await?;
            }
        }
        Ok(())
    }

    /// Whatever it played before, `play_from` is about its queue now.
    async fn use_queue(&self, leader: &Leader) -> Result<()> {
        let queue = format!("x-rincon-queue:{}#0", leader.id);
        let args = [("CurrentURI", queue.as_str()), ("CurrentURIMetaData", "")];
        self.tell(&leader.soap, "SetAVTransportURI", &args).await
    }

    async fn play_from(&self, leader: &Leader, index: usize) -> Result<()> {
        let number = index.saturating_add(1).to_string();
        let args = [("Unit", "TRACK_NR"), ("Target", number.as_str())];
        self.tell(&leader.soap, "Seek", &args).await?;
        self.tell(&leader.soap, "Play", &[("Speed", "1")]).await
    }

    async fn queue(&self, speaker: &Url, limit: usize) -> Result<Queue> {
        let mut queue = soap::queue(&self.http, speaker, 0, limit.min(PAGE)).await?;
        while queue.entries.len() < queue.total.min(limit) {
            sleep(BREATH).await;
            let page = soap::queue(&self.http, speaker, queue.entries.len(), PAGE).await?;
            if page.version != queue.version {
                tracing::debug!(
                    from = queue.version,
                    to = page.version,
                    "the queue changed while we read it"
                );
            }
            if page.entries.is_empty() {
                break;
            }
            Arc::make_mut(&mut queue.entries).extend(page.entries.iter().cloned());
        }
        Ok(queue)
    }
}

/// Of a speaker, with or without its port.
pub fn parse_address(address: &str) -> Option<SocketAddr> {
    let with_port = address.parse().ok();
    with_port.or_else(|| Some(SocketAddr::new(address.parse::<IpAddr>().ok()?, PORT)))
}

#[async_trait]
impl PlayerProtocol for Sonos {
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

    /// Its network card listens for this while everything else is off.
    async fn wake(&self, player: &PlayerId) -> Result<()> {
        let id = player.of_protocol(PROTOCOL_ID).ok_or(NO_PLAYER)?;
        let sleepers = self.sleepers().await.ok_or(Error::PlayerGone)?;
        // If it isn't there, it's awake by now, or gone
        if let Some(sleeper) = sleepers.iter().find(|sleeper| sleeper.id == id) {
            wake::wake(sleeper).await?;
        }
        Ok(())
    }

    async fn play(&self, leader: &PlayerId, items: &[QueueItem], start_at: usize) -> Result<()> {
        let span = self.span(leader);
        async {
            let _filling = self.filling.lock().await;
            let leader = self.leader(leader).await?;
            self.replace_queue(&leader, items, start_at).await
        }
        .instrument(span)
        .await
    }

    async fn enqueue(&self, leader: &PlayerId, items: &[QueueItem], place: Place) -> Result<()> {
        let span = self.span(leader);
        async {
            let _filling = self.filling.lock().await;
            let leader = self.leader(leader).await?;
            let number = number_in_queue(&leader.status);
            let state = leader.status.playback_state;
            let playing = matches!(state, PlaybackState::Playing | PlaybackState::Buffering);
            if playing && number.is_none() {
                return Err(Error::PlayerHasNoQueue);
            }
            if self.queue(&leader.soap, 1).await?.total == 0 {
                return self.replace_queue(&leader, items, 0).await;
            }
            for (n, batch) in items.chunks(BATCH).enumerate() {
                let at = match place {
                    Place::Next => number.unwrap_or(0) + n * BATCH + 1,
                    Place::Last => 0,
                };
                self.add(&leader, batch, at).await?;
            }
            Ok(())
        }
        .instrument(span)
        .await
    }

    async fn control(&self, leader: &PlayerId, action: Action) -> Result<()> {
        let span = self.span(leader);
        async {
            tracing::info!(?action, "telling the speaker");
            let group = self.group(leader).await?;
            match action {
                Action::Play => group.play().await?,
                Action::Pause => group.pause().await?,
                Action::Next => group.skip_to_next_track().await?,
                Action::Previous => group.skip_to_previous_track().await?,
                Action::Seek { position_ms } => group.seek(position_ms.max(0) as u64, None).await?,
                Action::Stop => {
                    let leader = self.leader(leader).await?;
                    self.tell(&leader.soap, "Stop", &[]).await?;
                }
                Action::Jump { index } => {
                    let leader = self.leader(leader).await?;
                    // Choosing the queue again would first take it back to its beginning
                    if number_in_queue(&leader.status).is_none() {
                        self.use_queue(&leader).await?;
                    }
                    self.play_from(&leader, index).await?;
                }
            }
            Ok(())
        }
        .instrument(span)
        .await
    }

    async fn set_group_volume(&self, leader: &PlayerId, volume: u8) -> Result<()> {
        let span = self.span(leader);
        async {
            tracing::info!(volume, "telling the speaker's group");
            Ok(self.group(leader).await?.set_volume(volume).await?)
        }
        .instrument(span)
        .await
    }

    async fn set_volume(&self, player: &PlayerId, volume: u8) -> Result<()> {
        let span = self.span(player);
        async {
            tracing::info!(volume, "telling the speaker");
            Ok(self.speaker(player).await?.set_volume(volume).await?)
        }
        .instrument(span)
        .await
    }

    async fn set_muted(&self, player: &PlayerId, muted: bool) -> Result<()> {
        let span = self.span(player);
        async {
            tracing::info!(muted, "telling the speaker");
            Ok(self.speaker(player).await?.set_mute(muted).await?)
        }
        .instrument(span)
        .await
    }

    async fn join(&self, player: &PlayerId, leader: &PlayerId) -> Result<()> {
        let span = self.span(player);
        async {
            if player == leader {
                return Err(Error::Invalid("A player can't join itself"));
            }
            let leader = self.leader(leader).await?;
            let topology = self.household()?.topology();
            let id = player.of_protocol(PROTOCOL_ID).ok_or(NO_PLAYER)?;
            let group = topology.group_of(&id.into()).ok_or(NO_PLAYER)?;
            if group.coordinator_id.as_str() == leader.id {
                return Ok(());
            }
            let uri = format!("x-rincon:{}", leader.id);
            let args = [("CurrentURI", uri.as_str()), ("CurrentURIMetaData", "")];
            self.tell(&self.soap_url(player)?, "SetAVTransportURI", &args)
                .await
        }
        .instrument(span)
        .await
    }

    async fn leave(&self, player: &PlayerId) -> Result<()> {
        let span = self.span(player);
        async {
            let speaker = self.soap_url(player)?;
            self.tell(&speaker, "BecomeCoordinatorOfStandaloneGroup", &[])
                .await
        }
        .instrument(span)
        .await
    }
}
