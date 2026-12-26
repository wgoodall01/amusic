//! Playing a library's music on speakers and such, which keep the queue. We only make it.

use super::comp::Comps;
use crate::attr::COMPOSER;
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::media_file;
use crate::model::{CompId, LibraryId, RecId, ReleaseId, TagId, TrackId};
use crate::player::{
    Action, ActionKind, Groupable, Live, MonitorInfo, MonitorState, Place, PlayState, PlayerIcon,
    PlayerId, QueueEntry, QueueItem, Seen, Source, Status,
};
use crate::repo;
use crate::repo::track::TrackRow;
use crate::service::comp::{CompPath, CompRef};
use chrono::{DateTime, Utc};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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
    /// The player whose music this one plays. That one has none here itself. Null if this one plays
    /// its own, alone or as the leader of a group.
    #[schema(required)]
    pub grouped_to: Option<PlayerId>,
    /// From 0 to 100. Null if it hasn't said yet.
    #[schema(required)]
    pub volume: Option<u8>,
    pub muted: bool,
    pub groupable: Groupable,
    /// What it's doing. Null for one that's grouped to another, and one that hasn't said yet.
    #[schema(required)]
    pub status: Option<PlayerStatus>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlayerStatus {
    pub state: PlayState,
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
    /// Of all the players in its group.
    #[schema(required)]
    pub group_volume: Option<u8>,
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
    pub id: TrackId,
    pub rec_id: RecId,
    pub rec_name: String,
    /// What it plays.
    pub comps: Vec<CompPath>,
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
    /// It has another queue, which isn't in here.
    Queue { player_id: PlayerId },
}

/// Players that speak one protocol, and how the server follows them.
#[derive(Debug, Serialize, ToSchema)]
pub struct MediaPlayerInfo {
    #[schema(example = "sonos")]
    pub protocol_id: String,
    pub name: String,
    pub state: MonitorState,
    /// When that began.
    pub since: DateTime<Utc>,
    /// Why following them last failed. It may work again by now.
    #[schema(required)]
    pub error: Option<String>,
    #[schema(required)]
    pub next_try_at: Option<DateTime<Utc>>,
    pub players: Vec<PlayerInfo>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PlayOn {
    pub library_id: LibraryId,
    pub what: Playable,
    /// Where in that to begin: the id of a track, or of a recording or composition for its first
    /// track. Only with `now`. The first track without it.
    pub start_at: Option<StartAt>,
    #[serde(default)]
    pub when: When,
    /// In a random order. If there are several recordings, each stays whole and in order. If there's only
    /// one, its tracks are shuffled.
    #[serde(default)]
    pub shuffle: bool,
}

/// Something to play, all of it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Playable {
    Track {
        track_id: TrackId,
    },
    Rec {
        rec_id: RecId,
    },
    Release {
        release_id: ReleaseId,
    },
    /// A work, or a part of one. The longest recording of it, unless you choose another.
    Comp {
        comp_id: CompId,
        rec_id: Option<RecId>,
    },
    /// Every work, in alphabetical order, each in its longest recording.
    Composer {
        tag_id: TagId,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum StartAt {
    Track(TrackId),
    Rec(RecId),
    Comp(CompId),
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
    pub grouped_to: Option<Option<PlayerId>>,
}

/// The players on the network, by name.
pub async fn list(ctx: &Ctx) -> Result<Vec<PlayerInfo>> {
    ctx.require_permission(&[Permission::Play]).await?;
    infos(ctx.app().players.list(), ctx).await
}

/// Waits for something that `seen` hasn't seen. The first time, that's everything.
pub async fn changes(seen: &mut Seen, ctx: &Ctx) -> Result<Vec<PlayerChange>> {
    ctx.require_permission(&[Permission::Play]).await?;
    let changes = ctx.app().players.changes(seen).await;
    let mut all = Vec::new();
    if let Some(list) = changes.list {
        let players = infos(list, ctx).await?;
        all.push(PlayerChange::Players { players });
    }
    let players = infos(changes.players, ctx).await?;
    all.extend(players.into_iter().map(|player| PlayerChange::Player {
        player: Box::new(player),
    }));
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
        all.push(MediaPlayerInfo {
            protocol_id: protocol_id.into(),
            name: name.into(),
            state,
            since,
            error,
            next_try_at,
            players: infos(players, ctx).await?,
        });
    }
    Ok(all)
}

/// Looks for all the players again, from the beginning.
pub async fn restart(ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().players.restart();
    Ok(())
}

pub async fn queue(id: &PlayerId, ctx: &Ctx) -> Result<Vec<PlayerEntry>> {
    ctx.require_permission(&[Permission::Play]).await?;
    let queue = ctx.app().players.queue(id)?;
    entries(queue.to_vec(), ctx).await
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

pub async fn update(id: &PlayerId, update: UpdatePlayer, ctx: &Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Play]).await?;
    let volumes = [update.volume, update.group_volume];
    if volumes.into_iter().flatten().any(|volume| volume > 100) {
        return Err(Error::Invalid("The volume goes from 0 to 100"));
    }
    let player = ctx.app().players.of(id)?;
    if let Some(leader) = update.grouped_to {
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

async fn infos(players: Vec<Live>, ctx: &Ctx) -> Result<Vec<PlayerInfo>> {
    let mut infos = Vec::new();
    for live in players {
        let status = match live.status() {
            Some(status) => Some(status_info(status, live.group_volume, ctx).await?),
            None => None,
        };
        let player = live.player;
        infos.push(PlayerInfo {
            protocol_id: player.id.protocol_id().into(),
            groupable: player.groupable,
            id: player.id,
            name: player.name,
            icon: player.icon,
            grouped_to: player.grouped_to,
            volume: live.volume.map(|volume| volume.level),
            muted: live.volume.is_some_and(|volume| volume.muted),
            status,
        });
    }
    Ok(infos)
}

async fn status_info(status: Status, group_volume: Option<u8>, ctx: &Ctx) -> Result<PlayerStatus> {
    Ok(PlayerStatus {
        state: status.state,
        source: status.source,
        current: entries(status.current.into_iter().collect(), ctx)
            .await?
            .pop(),
        index: status.index,
        position_ms: status.position_ms,
        can: status.can,
        group_volume,
    })
}

/// Says which of these are ours. What we can't find is only something from elsewhere.
async fn entries(all: Vec<QueueEntry>, ctx: &Ctx) -> Result<Vec<PlayerEntry>> {
    let mut wanted: HashMap<LibraryId, HashSet<TrackId>> = HashMap::new();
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
    ids: &[TrackId],
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Vec<PlayerTrack>> {
    let tracks = repo::track::some(ids, txn, ctx).await?;
    let names = rec_names(&tracks, txn, ctx).await?;
    let comps = comps_of(&tracks, txn, ctx).await?;
    let track = |track: TrackRow| PlayerTrack {
        library_id: library,
        id: track.id,
        rec_id: track.rec_id,
        rec_name: names.get(&track.rec_id).cloned().unwrap_or_default(),
        comps: track.comps.iter().map(|id| comps.info_path(*id)).collect(),
    };
    Ok(tracks.into_iter().map(track).collect())
}

async fn rec_names(
    tracks: &[TrackRow],
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<HashMap<RecId, String>> {
    let recs: HashSet<_> = tracks.iter().map(|track| track.rec_id).collect();
    let recs: Vec<_> = recs.into_iter().collect();
    let recs = repo::rec::list(Some(&recs), txn, ctx).await?;
    Ok(recs.into_iter().map(|rec| (rec.id, rec.name)).collect())
}

async fn comps_of(tracks: &[TrackRow], txn: &LibReadTxn, ctx: &Ctx) -> Result<Comps> {
    let comps: Vec<_> = tracks
        .iter()
        .flat_map(|track| &track.comps)
        .copied()
        .collect();
    Comps::some(&comps, txn, ctx).await
}

fn path(library: LibraryId, track: TrackId, extension: &str) -> String {
    format!("/api/v1/media/{library}/{track}/original.{extension}")
}

/// The other way round, from a whole address. Whichever address we have now, it's the same track.
fn ids(url: &str) -> Option<(LibraryId, TrackId)> {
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
    let mut tracks = tracks(&play.what, &txn, ctx).await?;
    if play.shuffle {
        tracks = shuffled(tracks);
    }
    if tracks.is_empty() {
        return Err(Error::Invalid("There's no recording of this to play"));
    }
    let start_at = match play.start_at {
        None => 0,
        Some(start) => first(start, &tracks, &txn, ctx)
            .await?
            .ok_or(Error::Invalid("There's no recording of the place to start"))?,
    };
    let names = rec_names(&tracks, &txn, ctx).await?;
    let comps = comps_of(&tracks, &txn, ctx).await?;
    let item = |track: &TrackRow| {
        let format = media_file::format(&track.path);
        let (extension, mime) = format.ok_or(Error::Invalid("There's a file that isn't music"))?;
        let work = track.comps.first().map(|comp| comps.info_path(*comp));
        let work = work.map(|comp| {
            let CompPath { id, name, path } = comp;
            path.into_iter().next().unwrap_or(CompRef { id, name }).name
        });
        Ok(QueueItem {
            path: path(library, track.id, extension),
            mime,
            title: track.title.clone(),
            artist: names.get(&track.rec_id).cloned().unwrap_or_default(),
            album: work.unwrap_or_default(),
            duration_ms: track.duration_ms,
        })
    };
    let items: Result<_> = tracks.iter().map(item).collect();
    Ok((items?, start_at))
}

/// Nobody wants the movements of ten symphonies mixed up.
fn shuffled(tracks: Vec<TrackRow>) -> Vec<TrackRow> {
    let mut recs: Vec<Vec<TrackRow>> = Vec::new();
    for track in tracks {
        match recs.last_mut() {
            Some(rec) if rec[0].rec_id == track.rec_id => rec.push(track),
            _ => recs.push(vec![track]),
        }
    }
    match &mut recs[..] {
        [only] => only.shuffle(&mut rand::rng()),
        several => several.shuffle(&mut rand::rng()),
    }
    recs.into_iter().flatten().collect()
}

async fn tracks(what: &Playable, txn: &LibReadTxn, ctx: &Ctx) -> Result<Vec<TrackRow>> {
    match what {
        Playable::Track { track_id } => repo::track::some(&[*track_id], txn, ctx).await,
        Playable::Rec { rec_id } => repo::track::of_rec(*rec_id, txn, ctx).await,
        Playable::Release { release_id } => {
            let mut all = Vec::new();
            for rec in repo::release::recs(*release_id, txn, ctx).await? {
                all.extend(repo::track::of_rec(rec, txn, ctx).await?);
            }
            Ok(all)
        }
        Playable::Comp { comp_id, rec_id } => of_comp(*comp_id, *rec_id, txn, ctx).await,
        Playable::Composer { tag_id } => {
            let attr = Some(COMPOSER.into());
            let tagged = repo::tagging::nodes("cmp", *tag_id, attr, txn, ctx).await?;
            let comps = Comps::some(&tagged, txn, ctx).await?;
            let mut all = Vec::new();
            for work in comps.outermost(&tagged) {
                all.extend(of_comp(work, None, txn, ctx).await?);
            }
            Ok(all)
        }
    }
}

/// From one recording, in order. The longest, if it isn't said which.
async fn of_comp(
    comp: CompId,
    rec: Option<RecId>,
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Vec<TrackRow>> {
    let with_parts = repo::comp::with_parts(comp, txn, ctx).await?;
    let recs = super::rec::of_comp(comp, &with_parts, txn, ctx).await?;
    let chosen = match rec {
        Some(rec) => recs.into_iter().find(|other| other.id == rec),
        None => recs.into_iter().next(),
    };
    let Some(chosen) = chosen else {
        return Ok(Vec::new());
    };
    let playing: HashSet<_> = chosen.tracks.iter().map(|track| track.id).collect();
    let mut tracks = repo::track::of_rec(chosen.id, txn, ctx).await?;
    tracks.retain(|track| playing.contains(&track.id));
    Ok(tracks)
}

async fn first(
    start: StartAt,
    tracks: &[TrackRow],
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Option<usize>> {
    Ok(match start {
        StartAt::Track(id) => tracks.iter().position(|track| track.id == id),
        StartAt::Rec(id) => tracks.iter().position(|track| track.rec_id == id),
        StartAt::Comp(id) => {
            let parts = repo::comp::with_parts(id, txn, ctx).await?;
            let plays = |track: &TrackRow| track.comps.iter().any(|comp| parts.contains(comp));
            tracks.iter().position(plays)
        }
    })
}
