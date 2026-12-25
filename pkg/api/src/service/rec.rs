//! Recordings: one performance each, made of tracks.

use super::comp::{CompInfo, Comps};
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::model::{CompId, LibraryId, RecId, Release, TagId, Tagging, TrackId};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::repo::rec::RecRow;
use crate::text::{Query, sort_key};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct RecInfo {
    pub id: RecId,
    /// Mostly who performs it, and when.
    pub name: String,
    /// What it plays. If that's several parts of one work, the smallest part that has them all.
    pub comps: Vec<CompInfo>,
    /// When it was recorded: 1970, 1970-03 or 1970-03-26.
    #[schema(required)]
    pub recorded: Option<String>,
    #[schema(required)]
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecDetail {
    #[serde(flatten)]
    pub info: RecInfo,
    #[schema(required)]
    pub notes: Option<String>,
    pub taggings: Vec<Tagging>,
    /// In order.
    pub tracks: Vec<TrackInfo>,
    /// The albums and such that it's on.
    pub releases: Vec<Release>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TrackInfo {
    pub id: TrackId,
    /// As its file has it. `comps` is more reliable.
    pub title: String,
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// What it plays. Mostly one, but none for applause.
    pub comps: Vec<CompInfo>,
}

/// As much of a recording as has to do with one composition.
#[derive(Debug, Serialize, ToSchema)]
pub struct CompRec {
    pub id: RecId,
    pub name: String,
    /// How long these tracks are.
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// In order, without those that only play something else.
    pub tracks: Vec<CompTrack>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CompTrack {
    pub id: TrackId,
    /// As its file has it.
    pub title: String,
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// Which parts of the composition it plays. If it plays all of it, or something that it's part of,
    /// the composition itself.
    pub comp_ids: Vec<CompId>,
}

/// What to look for.
#[derive(Default)]
pub struct RecFilter {
    /// Words from its name, its tags, or what it plays.
    pub q: String,
    /// Has this tag, or one that implies it...
    pub tag_id: Option<TagId>,
    /// ...with this attr. Empty for tags without one.
    pub attr: Option<String>,
    /// Plays this, some of it, or something that it's part of.
    pub comp_id: Option<CompId>,
}

/// By what they play, in the order of works, and then by date.
pub async fn search(
    library: LibraryId,
    filter: RecFilter,
    page: PageRef,
    ctx: &Ctx,
) -> Result<Paged<RecInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let mut only: Option<Vec<RecId>> = None;
    if let Some(tag) = filter.tag_id {
        only = Some(repo::tagging::nodes("rec", tag, filter.attr, &txn, ctx).await?);
    }
    if let Some(comp) = filter.comp_id {
        let playing = repo::rec::playing(comp, &txn, ctx).await?;
        only = Some(match only {
            Some(tagged) => {
                let playing: HashSet<_> = playing.into_iter().collect();
                tagged
                    .into_iter()
                    .filter(|id| playing.contains(id))
                    .collect()
            }
            None => playing,
        });
    }
    let recs = repo::rec::list(only.as_deref(), &txn, ctx).await?;
    let played: Vec<_> = recs.iter().flat_map(|rec| &rec.comps).copied().collect();
    let comps = match &only {
        Some(_) => Comps::some(&played, &txn, ctx).await?,
        None => Comps::all(&txn, ctx).await?,
    };
    let taggings = match &only {
        Some(only) => repo::tagging::of(only, &txn, ctx).await?,
        None => repo::tagging::of_all("rec", &txn, ctx).await?,
    };
    let taggings = |rec: &RecRow| taggings.get(&rec.id).map_or(&[][..], |all| all);

    let q = Query::new(&filter.q);
    let mut found = Vec::new();
    for rec in recs {
        let plays = comps.common(&rec.comps);
        if !q.is_empty() {
            let tags = taggings(&rec).iter().filter_map(|t| t.tag.as_ref());
            let mut text: Vec<_> = tags.map(|tag| tag.name.clone()).collect();
            text.push(rec.name.clone());
            text.extend(plays.iter().map(|comp| comps.text(*comp)));
            if !q.all_in(&text.join(" ")) {
                continue;
            }
        }
        found.push((rec, plays));
    }
    let page = page.sorted(found, |(rec, plays)| {
        // A part is with its work, so that they're in order by date
        let work = plays
            .first()
            .and_then(|comp| comps.path(*comp).first().map(|w| w.id));
        let work = work.map_or("~".into(), |work| comps.sort_key(work));
        let recorded = recorded(taggings(rec)).unwrap_or("~".into());
        format!("{work}\n{recorded}\t{}\t{}", sort_key(&rec.name), rec.id)
    })?;
    let records = page.records.into_iter().map(|(rec, plays)| {
        let taggings = taggings(&rec);
        info(rec, &plays, &comps, taggings)
    });
    Ok(Paged {
        records: records.collect(),
        next_cursor: page.next_cursor,
    })
}

pub async fn get(library: LibraryId, id: RecId, ctx: &Ctx) -> Result<RecDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let rec = repo::rec::get(id, &txn, ctx).await?;
    let rec = rec.ok_or(Error::NotFound("recording"))?;
    let mut taggings = repo::tagging::of(&[id], &txn, ctx).await?;
    let taggings = taggings.remove(&id).unwrap_or_default();
    let tracks = repo::track::of_rec(id, &txn, ctx).await?;
    let plays: Vec<_> = tracks
        .iter()
        .flat_map(|track| &track.comps)
        .copied()
        .collect();
    let comps = Comps::some(&plays, &txn, ctx).await?;
    let plays = comps.common(&plays);
    let infos = |ids: &[CompId]| ids.iter().map(|comp| comps.info(*comp)).collect();
    Ok(RecDetail {
        info: RecInfo {
            id,
            name: rec.name,
            comps: infos(&plays),
            recorded: recorded(&taggings),
            duration_ms: tracks.iter().map(|track| track.duration_ms).sum(),
        },
        notes: rec.notes,
        taggings,
        releases: repo::release::of_rec(id, &txn, ctx).await?,
        tracks: tracks
            .into_iter()
            .map(|track| TrackInfo {
                id: track.id,
                title: track.title,
                duration_ms: track.duration_ms,
                comps: infos(&track.comps),
            })
            .collect(),
    })
}

/// The recordings of a composition, with the longest first. `with_parts` has its id and those of all its parts.
pub(super) async fn of_comp(
    comp: CompId,
    with_parts: &[CompId],
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<Vec<CompRec>> {
    let with_parts: HashSet<_> = with_parts.iter().collect();
    let mut tracks: HashMap<RecId, Vec<CompTrack>> = HashMap::new();
    for track in repo::track::playing(comp, txn, ctx).await? {
        let mut comp_ids = Vec::new();
        for id in track.comps {
            let id = if with_parts.contains(&id) { id } else { comp };
            if !comp_ids.contains(&id) {
                comp_ids.push(id);
            }
        }
        tracks.entry(track.rec_id).or_default().push(CompTrack {
            id: track.id,
            title: track.title,
            duration_ms: track.duration_ms,
            comp_ids,
        });
    }
    let ids: Vec<_> = tracks.keys().copied().collect();
    let recs = repo::rec::list(Some(&ids), txn, ctx).await?;
    let recs = recs.into_iter().map(|rec| {
        let tracks = tracks.remove(&rec.id).unwrap_or_default();
        CompRec {
            id: rec.id,
            name: rec.name,
            duration_ms: tracks.iter().map(|track| track.duration_ms).sum(),
            tracks,
        }
    });
    let mut recs: Vec<_> = recs.collect();
    recs.sort_by_cached_key(|rec| {
        let id = rec.id.to_string();
        (Reverse(rec.duration_ms), sort_key(&rec.name), id)
    });
    Ok(recs)
}

/// These, in the same order.
pub(super) async fn infos(ids: &[RecId], txn: &LibReadTxn, ctx: &Ctx) -> Result<Vec<RecInfo>> {
    let recs = repo::rec::list(Some(ids), txn, ctx).await?;
    let played: Vec<_> = recs.iter().flat_map(|rec| &rec.comps).copied().collect();
    let comps = Comps::some(&played, txn, ctx).await?;
    let taggings = repo::tagging::of(ids, txn, ctx).await?;
    let mut infos: HashMap<_, _> = recs
        .into_iter()
        .map(|rec| {
            let taggings = taggings.get(&rec.id).map_or(&[][..], |all| all);
            let plays = comps.common(&rec.comps);
            (rec.id, info(rec, &plays, &comps, taggings))
        })
        .collect();
    Ok(ids.iter().filter_map(|id| infos.remove(id)).collect())
}

fn info(rec: RecRow, plays: &[CompId], comps: &Comps, taggings: &[Tagging]) -> RecInfo {
    RecInfo {
        id: rec.id,
        name: rec.name,
        comps: plays.iter().map(|comp| comps.info(*comp)).collect(),
        recorded: recorded(taggings),
        duration_ms: rec.duration_ms,
    }
}

fn recorded(taggings: &[Tagging]) -> Option<String> {
    let mut all = taggings.iter();
    all.find(|t| t.attr.as_deref() == Some("recorded"))?
        .value
        .clone()
}
