//! Playing a library's music on speakers and such, which keep the queue. We only make it.

use super::config::{self, SetConfig};
use super::rec::{RecRef, Recs};
use super::work::{WorkPath, Works};
use crate::attr::COMPOSER;
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::media_file;
use crate::model::{LibraryId, RecId, TagId, WorkId};
use crate::player::{
    Action, ActionKind, Battery, Groupable, MonitorInfo, MonitorState, NowPlaying, PageGroup,
    Place, PlaybackState, Player, PlayerIcon, PlayerId, QueueEntry, QueueItem, QueueState, Source,
    TransportState, WatchCursor,
};
use crate::repo;
use crate::repo::rec::RecRow;
use chrono::{DateTime, Utc};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct PlayerInfo {
    pub id: PlayerId,
    /// What the id begins with.
    #[schema(example = "sonos")]
    pub protocol_id: String,
    /// Mostly the room it's in.
    pub name: String,
    pub icon: PlayerIcon,
    pub groupable: Groupable,
    /// Null if it has none, or hasn't said yet.
    #[schema(required)]
    pub battery: Option<Battery>,
    /// Before anything else, somebody has to wake it. Until then, whatever this says of it may be old.
    pub requires_wake: bool,
    /// Null if we know nothing.
    #[schema(required)]
    pub playback_state: Option<PlayerPlaybackState>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlayerPlaybackState {
    /// It plays what its leader does.
    Follower {
        leader_id: PlayerId,
        /// From 0 to 100. Null if it hasn't said yet.
        #[schema(required)]
        volume: Option<u8>,
        muted: bool,
    },
    /// It plays its own, alone or for a group.
    Leader {
        /// From 0 to 100. Null if it hasn't said yet.
        #[schema(required)]
        volume: Option<u8>,
        muted: bool,
        /// Of all the players in its group.
        #[schema(required)]
        group_volume: Option<u8>,
        /// Null if it hasn't said yet.
        #[schema(required)]
        now: Option<Box<PlayerNowPlaying>>,
    },
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlayerNowPlaying {
    pub transport: TransportState,
    pub source: Source,
    /// What's playing, or would be. Null if there's nothing.
    #[schema(required)]
    pub current: Option<PlayerEntry>,
    /// Where that is in the queue, from 0. Null if it isn't from the queue.
    #[schema(required)]
    pub index: Option<usize>,
    #[schema(required)]
    pub position_ms: Option<i64>,
    /// What it can do now.
    pub can: Vec<ActionKind>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlayerQueue {
    pub state: QueueState,
    pub entries: Vec<PlayerEntry>,
}

/// Something that a player has. It may come from another app.
#[derive(Debug, Serialize, ToSchema)]
pub struct PlayerEntry {
    #[schema(required)]
    pub title: Option<String>,
    #[schema(required)]
    pub artist: Option<String>,
    #[schema(required)]
    pub album: Option<String>,
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// What it is here. Null if it isn't from a library, or if you may not read that.
    #[schema(required)]
    pub track: Option<PlayerTrack>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PlayerTrack {
    pub library_id: LibraryId,
    pub id: RecId,
    /// The recording it's part of, or if it's part of nothing, its own id.
    pub rec_id: RecId,
    /// Who performs it, and when, or else the name of the recording.
    pub rec_name: String,
    /// That recording, and what it's part of, from the top down. Those without a name aren't here.
    pub path: Vec<RecRef>,
    /// What it plays.
    pub works: Vec<WorkPath>,
}

/// What a device needs to play something by itself.
#[derive(Debug, Serialize, ToSchema)]
pub struct TracksToPlay {
    /// In order.
    pub entries: Vec<PlayerEntry>,
    /// Which of those to begin with, from 0.
    pub start_at: usize,
}

/// Something that changed.
#[derive(Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlayerChange {
    /// These are all the players now, by name.
    Players { players: Vec<PlayerInfo> },
    /// This is how one of them is now.
    Player { player: Box<PlayerInfo> },
    /// Its queue changed, or the state of that, which isn't in here.
    Queue { player_id: PlayerId },
}

/// Players that speak one protocol, and how the server follows them.
#[derive(Debug, Serialize, ToSchema)]
pub struct MediaPlayerInfo {
    #[schema(example = "sonos")]
    pub protocol_id: String,
    pub name: String,
    /// Whether an admin wants it. If not, it has no players, and nobody looks for them.
    pub enabled: bool,
    pub state: MonitorState,
    /// When that began.
    pub since: DateTime<Utc>,
    /// Why following them last failed. It may work again by now.
    #[schema(required)]
    pub error: Option<String>,
    #[schema(required)]
    pub next_try_at: Option<DateTime<Utc>>,
    pub players: Vec<PlayerDetails>,
}

/// A player, and what only an admin wants to know.
#[derive(Debug, Serialize, ToSchema)]
pub struct PlayerDetails {
    #[serde(flatten)]
    pub player: PlayerInfo,
    /// The maker's number for it.
    #[schema(required)]
    pub serial: Option<String>,
    /// IPv4 or IPv6.
    #[schema(required, value_type = Option<String>, example = "192.168.1.20")]
    pub ip: Option<IpAddr>,
    /// Pages that it has about itself, on the network it's on.
    pub pages: Vec<PageGroup>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PlayOn {
    pub library_id: LibraryId,
    pub what: Playable,
    /// Where in that to begin: the id of a track, or of any recording or work for its first
    /// track. Only with `now`. The first track without it.
    pub start_at: Option<StartAt>,
    #[serde(default)]
    pub when: When,
    /// In a random order. If there are performances of several works, each stays whole and in order. If
    /// there's only one, its tracks are shuffled.
    #[serde(default)]
    pub shuffle: bool,
}

/// Something to play, all of it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Playable {
    /// An album, a part of one, or a track.
    Rec { rec_id: RecId },
    /// A work, or a part of one. The longest performance of it, unless you choose another by the
    /// recording it's in.
    Work {
        work_id: WorkId,
        rec_id: Option<RecId>,
    },
    /// Every work, in alphabetical order, each in its longest performance.
    Composer { tag_id: TagId },
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum StartAt {
    Rec(RecId),
    Work(WorkId),
}

#[derive(Debug, Clone, Copy, Default, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Instead of the queue.
    #[default]
    Now,
    /// After what's playing.
    Next,
    /// At the end of the queue.
    Last,
}

/// What's absent stays the same.
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct UpdatePlayer {
    /// From 0 to 100.
    pub volume: Option<u8>,
    pub muted: Option<bool>,
    /// Of its whole group, which it has to lead. Keeps the differences between the players.
    pub group_volume: Option<u8>,
    /// The player to join. With null, it leaves its group.
    #[serde(default, deserialize_with = "super::nullable")]
    #[schema(value_type = Option<PlayerId>)]
    pub leader_id: Option<Option<PlayerId>>,
}

/// What's absent stays the same.
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct UpdateMediaPlayer {
    pub enabled: Option<bool>,
}

/// The players on the network, by name.
pub async fn list(ctx: &Ctx) -> Result<Vec<PlayerInfo>> {
    ctx.require_permission(&[Permission::Play]).await?;
    infos(ctx.app().players.list(), ctx).await
}

/// Waits for something that `cursor` hasn't been told. The first time, that's everything.
pub async fn changes(cursor: &mut WatchCursor, ctx: &Ctx) -> Result<Vec<PlayerChange>> {
    ctx.require_permission(&[Permission::Play]).await?;
    let changes = ctx.app().players.changes(cursor).await;
    let mut all = Vec::new();
    if let Some(list) = changes.list {
        let players = infos(list, ctx).await?;
        all.push(PlayerChange::Players { players });
    }
    if let Some(player) = changes.player {
        let player = Box::new(info(player, ctx).await?);
        all.push(PlayerChange::Player { player });
    }
    let queues = changes.queues.into_iter();
    all.extend(queues.map(|player_id| PlayerChange::Queue { player_id }));
    Ok(all)
}

/// Every protocol.
pub async fn protocols(ctx: &Ctx) -> Result<Vec<MediaPlayerInfo>> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let mut all = Vec::new();
    for monitor in ctx.app().players.monitors() {
        let MonitorInfo {
            protocol_id,
            name,
            state,
            since,
            error,
            next_try_at,
            players,
        } = monitor;
        let mut details = Vec::new();
        for mut player in players {
            details.push(PlayerDetails {
                serial: player.serial.take(),
                ip: player.ip,
                pages: std::mem::take(&mut player.pages),
                player: info(player, ctx).await?,
            });
        }
        all.push(MediaPlayerInfo {
            protocol_id: protocol_id.into(),
            name: name.into(),
            enabled: ctx.app().players.enabled(protocol_id).await?,
            state,
            since,
            error,
            next_try_at,
            players: details,
        });
    }
    Ok(all)
}

/// Saves this as a setting, and the monitor begins or stops at once.
pub async fn update_protocol(
    protocol_id: &str,
    update: UpdateMediaPlayer,
    ctx: &mut Ctx,
) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().players.enabled(protocol_id).await?; // There is one
    if let Some(enabled) = update.enabled {
        let id = format!("media_player.{protocol_id}.enabled");
        let value = enabled.into();
        config::set(id, SetConfig { value }, ctx).await?;
    }
    Ok(())
}

/// Looks for all the players again, from the beginning.
pub async fn restart(ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().players.restart();
    Ok(())
}

pub async fn queue(id: &PlayerId, ctx: &Ctx) -> Result<PlayerQueue> {
    ctx.require_permission(&[Permission::Play]).await?;
    let queue = ctx.app().players.queue(id)?;
    Ok(PlayerQueue {
        state: queue.state,
        entries: entries(queue.entries.to_vec(), ctx).await?,
    })
}

pub async fn play(id: &PlayerId, play: PlayOn, ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Read, Permission::Play])
        .await?;
    let player = ctx.app().players.of(id)?;
    let (items, start_at) = items(&play, ctx).await?;
    match play.when {
        When::Now => player.play(id, &items, start_at).await,
        When::Next => player.enqueue(id, &items, Place::Next).await,
        When::Last => player.enqueue(id, &items, Place::Last).await,
    }
}

/// The tracks that a player would get, for a device that keeps its own queue.
pub async fn tracks_to_play(play: PlayOn, ctx: &Ctx) -> Result<TracksToPlay> {
    ctx.require_permission(&[Permission::Read]).await?;
    let (items, start_at) = items(&play, ctx).await?;
    let entry = |item: QueueItem| QueueEntry {
        url: item.path,
        title: Some(item.title),
        artist: Some(item.artist),
        album: Some(item.album),
        duration_ms: item.duration_ms,
    };
    let entries = entries(items.into_iter().map(entry).collect(), ctx).await?;
    Ok(TracksToPlay { entries, start_at })
}

pub async fn control(id: &PlayerId, action: Action, ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Play]).await?;
    ctx.app().players.of(id)?.control(id, action).await
}

/// Returns once it's awake.
pub async fn wake(id: &PlayerId, ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Play]).await?;
    ctx.app().players.wake(id).await
}

pub async fn update(id: &PlayerId, update: UpdatePlayer, ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Play]).await?;
    let volumes = [update.volume, update.group_volume];
    if volumes.into_iter().flatten().any(|volume| volume > 100) {
        return Err(Error::Invalid("The volume goes from 0 to 100"));
    }
    let player = ctx.app().players.of(id)?;
    if let Some(leader) = update.leader_id {
        match leader {
            Some(leader) => ctx.app().players.join(id, &leader).await?,
            None => player.leave(id).await?,
        }
    }
    if let Some(volume) = update.group_volume {
        player.set_group_volume(id, volume).await?;
    }
    if let Some(volume) = update.volume {
        player.set_volume(id, volume).await?;
    }
    if let Some(muted) = update.muted {
        player.set_muted(id, muted).await?;
    }
    Ok(())
}

async fn infos(players: Vec<Player>, ctx: &Ctx) -> Result<Vec<PlayerInfo>> {
    let mut infos = Vec::new();
    for player in players {
        infos.push(info(player, ctx).await?);
    }
    Ok(infos)
}

async fn info(player: Player, ctx: &Ctx) -> Result<PlayerInfo> {
    let (volume, muted) = match player.volume() {
        Some(volume) => (Some(volume.level), volume.muted),
        None => (None, false),
    };
    let playback_state = match player.playback_state {
        Some(PlaybackState::Follower { leader_id, .. }) => Some(PlayerPlaybackState::Follower {
            leader_id,
            volume,
            muted,
        }),
        Some(PlaybackState::Leader {
            group_volume, now, ..
        }) => Some(PlayerPlaybackState::Leader {
            volume,
            muted,
            group_volume,
            now: match now {
                Some(now) => Some(Box::new(now_playing(now, ctx).await?)),
                None => None,
            },
        }),
        None => None,
    };
    Ok(PlayerInfo {
        protocol_id: player.id.protocol_id().into(),
        id: player.id,
        name: player.name,
        icon: player.icon,
        groupable: player.groupable,
        battery: player.battery,
        requires_wake: player.requires_wake,
        playback_state,
    })
}

async fn now_playing(now: NowPlaying, ctx: &Ctx) -> Result<PlayerNowPlaying> {
    Ok(PlayerNowPlaying {
        position_ms: now.position_now(),
        transport: now.transport,
        source: now.source,
        current: entries(now.current.into_iter().collect(), ctx).await?.pop(),
        index: now.index,
        can: now.can,
    })
}

/// Says which of these are ours. What we can't find is only something from elsewhere.
async fn entries(all: Vec<QueueEntry>, ctx: &Ctx) -> Result<Vec<PlayerEntry>> {
    let mut wanted: HashMap<LibraryId, HashSet<RecId>> = HashMap::new();
    if ctx.has_permission(&[Permission::Read]).await {
        for (library, track) in all.iter().filter_map(|entry| ids(&entry.url)) {
            wanted.entry(library).or_default().insert(track);
        }
    }
    let mut ours = HashMap::new();
    for (library, tracks) in wanted {
        let Ok(txn) = ctx.read_library(library).await else {
            continue;
        };
        let tracks: Vec<_> = tracks.into_iter().collect();
        for track in known(library, &tracks, &txn, ctx).await? {
            ours.insert((library, track.id), track);
        }
    }
    let entry = |entry: QueueEntry| PlayerEntry {
        track: ids(&entry.url).and_then(|ids| ours.get(&ids).cloned()),
        title: entry.title,
        artist: entry.artist,
        album: entry.album,
        duration_ms: entry.duration_ms,
    };
    Ok(all.into_iter().map(entry).collect())
}

async fn known(
    library: LibraryId,
    ids: &[RecId],
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Vec<PlayerTrack>> {
    let recs = Recs::some(ids, txn, ctx).await?;
    let tracks = ids.iter().filter_map(|id| recs.get(*id));
    let track = |track: &RecRow| {
        let rec_id = recs.performance(track.id);
        PlayerTrack {
            library_id: library,
            id: track.id,
            rec_id,
            rec_name: recs.performance_name(&[track.id]),
            path: recs.path(Some(rec_id)),
            works: track
                .works
                .iter()
                .map(|id| recs.works.info_path(*id))
                .collect(),
        }
    };
    Ok(tracks.map(track).collect())
}

fn path(library: LibraryId, track: RecId, extension: &str) -> String {
    format!("/api/v1/media/{library}/{track}/original.{extension}")
}

/// The other way round, from a whole address. Whichever address we have now, it's the same track.
fn ids(url: &str) -> Option<(LibraryId, RecId)> {
    let (_, rest) = url.split_once("/api/v1/media/")?;
    let mut parts = rest.split('/');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// What to play, and which of those to begin with.
async fn items(play: &PlayOn, ctx: &Ctx) -> Result<(Vec<QueueItem>, usize)> {
    let library = play.library_id;
    let has_folder = {
        let txn = ctx.read_app().await?;
        let known = repo::server_library::get(library, &txn).await?;
        known.is_some_and(|known| known.media_root_subpath.is_some())
    };
    let txn = ctx.read_library(library).await?;
    if !has_folder {
        return Err(Error::NoMusicFolder);
    }
    let tracks = tracks(&play.what, &txn, ctx).await?;
    if tracks.is_empty() {
        return Err(Error::Invalid("There's no recording of this to play"));
    }
    let recs = Recs::some(&tracks, &txn, ctx).await?;
    let tracks = if play.shuffle {
        shuffled(tracks, &recs)
    } else {
        tracks
    };
    let start_at = match play.start_at {
        None => 0,
        Some(start) => first(start, &tracks, &recs, &txn, ctx)
            .await?
            .ok_or(Error::Invalid("There's no recording of the place to start"))?,
    };
    let item = |id: &RecId| {
        let file = recs.file(*id).ok_or(Error::NotFound("file"))?;
        let format = media_file::format(&file.path);
        let (extension, mime) = format.ok_or(Error::Invalid("There's a file that isn't music"))?;
        // A movement says which symphony it's of, and a song which album it's on
        let work = work(*id, &recs).filter(|work| !work.path.is_empty());
        let album = match work {
            Some(mut work) => work.path.swap_remove(0).name,
            None => recs.path(Some(*id)).swap_remove(0).name,
        };
        Ok(QueueItem {
            path: path(library, *id, extension),
            mime,
            title: file.title.clone(),
            artist: recs.performance_name(&[*id]),
            album,
            duration_ms: file.duration_ms,
        })
    };
    let items: Result<_> = tracks.iter().map(item).collect();
    Ok((items?, start_at))
}

/// The first thing that a track plays.
fn work(track: RecId, recs: &Recs) -> Option<WorkPath> {
    let id = recs.get(track)?.works.first()?;
    Some(recs.works.info_path(*id))
}

/// Nobody wants the movements of ten symphonies mixed up, so each performance stays whole. If there's
/// only one, its tracks are shuffled.
fn shuffled(tracks: Vec<RecId>, recs: &Recs) -> Vec<RecId> {
    struct Performance {
        rec: RecId,
        work: Option<WorkId>,
        tracks: Vec<RecId>,
    }
    let mut all: Vec<Performance> = Vec::new();
    for track in tracks {
        let rec = recs.performance(track);
        let work = work(track, recs).map(|work| work.path.first().map_or(work.id, |root| root.id));
        let found = match work {
            Some(_) => all.iter_mut().find(|p| p.rec == rec && p.work == work),
            // Applause stays with what it's for
            None => all.last_mut().filter(|last| last.rec == rec),
        };
        match found {
            Some(performance) => performance.tracks.push(track),
            None => all.push(Performance {
                rec,
                work,
                tracks: vec![track],
            }),
        }
    }
    match &mut all[..] {
        [only] => only.tracks.shuffle(&mut rand::rng()),
        several => several.shuffle(&mut rand::rng()),
    }
    all.into_iter().flat_map(|p| p.tracks).collect()
}

/// In order.
async fn tracks(what: &Playable, txn: &LibReadTxn, ctx: &Ctx) -> Result<Vec<RecId>> {
    match what {
        Playable::Rec { rec_id } => {
            let recs = Recs::whole(&[*rec_id], txn, ctx).await?;
            Ok(recs.tracks(*rec_id))
        }
        Playable::Work { work_id, rec_id } => of_work(*work_id, *rec_id, txn, ctx).await,
        Playable::Composer { tag_id } => {
            let attr = Some(COMPOSER.into());
            let tagged = repo::tagging::nodes("wrk", *tag_id, attr, txn, ctx).await?;
            let works = Works::some(&tagged, txn, ctx).await?;
            let mut all = Vec::new();
            for work in works.outermost(&tagged) {
                all.extend(of_work(work, None, txn, ctx).await?);
            }
            Ok(all)
        }
    }
}

/// From one performance, in order. The longest, if it isn't said which.
async fn of_work(
    work: WorkId,
    rec: Option<RecId>,
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Vec<RecId>> {
    let mut recs = super::rec::of_work(work, txn, ctx).await?.into_iter();
    let chosen = recs.find(|other| rec.is_none_or(|rec| other.id == rec));
    let tracks = chosen.into_iter().flat_map(|rec| rec.tracks);
    Ok(tracks.map(|track| track.id).collect())
}

async fn first(
    start: StartAt,
    tracks: &[RecId],
    recs: &Recs,
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Option<usize>> {
    Ok(match start {
        StartAt::Rec(id) => tracks.iter().position(|track| recs.is_in(*track, id)),
        StartAt::Work(id) => {
            let parts = repo::work::with_parts(id, txn, ctx).await?;
            let works = |track: RecId| recs.get(track).map_or(&[][..], |rec| &rec.works);
            let plays = |track: &RecId| works(*track).iter().any(|work| parts.contains(work));
            tracks.iter().position(plays)
        }
    })
}
