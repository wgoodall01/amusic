//! Recordings: albums, sets, parts of those, and single tracks. They're a tree, as works are. A track is
//! one with a file, or one that we know of but whose file is missing.

use super::work::{WorkPath, Works};
use crate::attr::{Attrs, NodeKind, RECORDED};
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::model::{LibraryId, RecId, Tag, TagId, Tagging, VARIANT, WorkId};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::repo::rec::{FileRow, RecRow};
use crate::repo::tagging::Taggings;
use crate::text::{Query, sort_key};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RecRef {
    pub id: RecId,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecKind {
    /// An album, or anything else that tracks are in.
    Set,
    Track,
    /// We know that it's on the album, but don't have its file, so it can't be played.
    MissingTrack,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecInfo {
    pub id: RecId,
    pub kind: RecKind,
    /// If it has none of its own, it's called after what it plays. Empty for a missing track of
    /// which we know neither.
    pub name: String,
    /// Who performs all of it, and when: "Georg Solti / Chicago Symphony Orchestra, 1970". Empty if
    /// that isn't known, or isn't the same for all of it.
    pub by: String,
    /// What it's part of, from the top down, without those that have no name.
    pub path: Vec<RecRef>,
    /// What's said about it. What's said about what it's part of isn't repeated here.
    pub taggings: Vec<Tagging>,
    /// For a track: its title, as its file has it. Null for all others.
    #[schema(required)]
    pub title: Option<String>,
    /// Without what's missing.
    #[schema(required)]
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecDetail {
    #[serde(flatten)]
    pub info: RecInfo,
    /// What's said about the things it's part of, and is true of it too.
    pub inherited: Vec<Tagging>,
    #[schema(required)]
    pub notes: Option<String>,
    /// What it plays. If that's several parts of one work, the smallest part that has them all.
    pub works: Vec<WorkPath>,
    /// Its parts and tracks, in order. Empty for a track.
    pub parts: Vec<RecPart>,
}

/// A track, or a part with more in it.
#[derive(Debug, Serialize, ToSchema)]
pub struct RecPart {
    pub id: RecId,
    pub kind: RecKind,
    /// If it has none of its own, it's called after what it plays. Empty for a missing track of
    /// which we know neither.
    pub name: String,
    /// Who performs all of it, and when. Empty if that isn't known, or isn't the same for all of it.
    pub by: String,
    /// What's said about it, but not about what it's part of.
    pub taggings: Vec<Tagging>,
    /// For a track: its title, as its file has it. Null for all others.
    #[schema(required)]
    pub title: Option<String>,
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// What it plays. None for applause.
    pub works: Vec<WorkPath>,
    /// Its own parts and tracks, in order.
    #[schema(no_recursion)]
    pub parts: Vec<RecPart>,
}

/// A performance of a work: all the tracks with the same parent that play some of it.
#[derive(Debug, Serialize, ToSchema)]
pub struct WorkRec {
    /// Of the recording that has the tracks. A track that's part of nothing is its own.
    pub id: RecId,
    /// Who performs it, and when, or else the name of the recording.
    pub name: String,
    /// How all of it differs from the usual: live, remix, cover. Mostly empty.
    pub variants: Vec<Tag>,
    /// The recording that has the tracks, and what that's part of, from the top down. Those without a
    /// name aren't here.
    pub path: Vec<RecRef>,
    /// How long these tracks are.
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// In order.
    pub tracks: Vec<WorkTrack>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkTrack {
    pub id: RecId,
    /// As its file has it.
    pub title: String,
    #[schema(required)]
    pub duration_ms: Option<i64>,
    /// Which parts of the work it plays. If the work has no parts, the work itself.
    pub work_ids: Vec<WorkId>,
}

/// What to look for.
#[derive(Default)]
pub struct RecFilter {
    /// Words from its name, its tags, its searchable attributes, or what it plays.
    pub q: String,
    /// Has this tag, or one that implies it...
    pub tag_id: Option<TagId>,
    /// ...with this attr. Empty for tags without one.
    pub attr: Option<String>,
}

/// In alphabetical order, and then by the attributes that lists show, such as the album artist. What's part of
/// something else is only found by its own name or tags.
pub async fn search(
    library: LibraryId,
    filter: RecFilter,
    page: PageRef,
    ctx: &Ctx,
) -> Result<Paged<RecInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let (recs, tagged) = match filter.tag_id {
        Some(tag) => {
            let tagged = repo::tagging::nodes("rec", tag, filter.attr, &txn, ctx).await?;
            let recs = Recs::whole(&tagged, &txn, ctx).await?;
            (recs, Some(HashSet::<RecId>::from_iter(tagged)))
        }
        None => (Recs::all(&txn, ctx).await?, None),
    };
    let q = Query::new(&filter.q);
    let found = recs.by_id.values().filter(|rec| match &tagged {
        Some(tagged) => tagged.contains(&rec.id) && q.all_in(&recs.text(rec.id)),
        None if rec.parent_id.is_none() => q.all_in(&recs.text(rec.id)),
        None => !q.is_empty() && q.any_in(&recs.name(rec.id)) && q.all_in(&recs.text(rec.id)),
    });
    let found = found.map(|rec| rec.id).collect();
    let page = page.sorted(found, |id| recs.sort_key(*id))?;
    Ok(Paged {
        records: page.records.iter().map(|id| recs.info(*id)).collect(),
        next_cursor: page.next_cursor,
    })
}

pub async fn get(library: LibraryId, id: RecId, ctx: &Ctx) -> Result<RecDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let recs = Recs::whole(&[id], &txn, ctx).await?;
    let rec = recs.by_id.get(&id).ok_or(Error::NotFound("recording"))?;
    let own = recs.taggings.get(&id).map_or(0, Vec::len);
    let works = recs.works.common(&recs.plays(id));
    Ok(RecDetail {
        info: recs.info(id),
        inherited: recs.said(id).into_iter().skip(own).cloned().collect(),
        notes: rec.notes.clone(),
        works: works.iter().map(|id| recs.works.info_path(*id)).collect(),
        parts: recs.parts(id),
    })
}

/// The performances of a work, with the longest first.
pub(super) async fn of_work(work: WorkId, txn: &LibReadTxn, ctx: &Ctx) -> Result<Vec<WorkRec>> {
    Ok(performances(work, txn, ctx).await?.1)
}

/// The same, with the recordings that they're from.
pub(super) async fn performances(
    work: WorkId,
    txn: &LibReadTxn,
    ctx: &Ctx,
) -> Result<(Recs, Vec<WorkRec>)> {
    let playing = repo::rec::playing(work, txn, ctx).await?;
    let ids: Vec<_> = playing.iter().map(|(id, _)| *id).collect();
    let recs = Recs::some(&ids, txn, ctx).await?;
    let mut performances: HashMap<RecId, Vec<(Option<i64>, WorkTrack)>> = HashMap::new();
    for (id, work_ids) in playing {
        let track = &recs.by_id[&id];
        // A missing track is no performance
        let Some(file) = &track.file else { continue };
        let tracks = performances.entry(recs.performance(id)).or_default();
        let info = WorkTrack {
            id,
            title: file.title.clone(),
            duration_ms: file.duration_ms,
            work_ids,
        };
        tracks.push((track.position, info));
    }
    let performances = performances.into_iter().map(|(id, mut tracks)| {
        tracks.sort_by_key(|(position, _)| *position);
        let tracks: Vec<_> = tracks.into_iter().map(|(_, track)| track).collect();
        let ids: Vec<_> = tracks.iter().map(|track| track.id).collect();
        WorkRec {
            id,
            name: recs.performance_name(&ids),
            variants: recs.variants(&ids),
            path: recs.path(Some(id)),
            duration_ms: tracks.iter().map(|track| track.duration_ms).sum(),
            tracks,
        }
    });
    let mut performances: Vec<_> = performances.collect();
    performances.sort_by_cached_key(|rec| {
        let id = rec.id.to_string();
        (Reverse(rec.duration_ms), sort_key(&rec.name), id)
    });
    Ok((recs, performances))
}

/// Recordings, what's said about them, and what they play.
pub(super) struct Recs {
    by_id: HashMap<RecId, RecRow>,
    /// In order.
    inside: HashMap<RecId, Vec<RecId>>,
    taggings: Taggings<RecId>,
    pub(super) works: Works,
    attrs: Attrs,
}

/// How many performers a name has at most.
const MOST: usize = 3;

impl Recs {
    async fn all(txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let recs = repo::rec::all(txn, ctx).await?;
        let taggings = repo::tagging::of_all("rec", txn, ctx).await?;
        let works = Works::all(txn, ctx).await?;
        Self::new(recs, taggings, works, txn, ctx).await
    }

    /// These, and all that they're part of, but not what else is in there.
    pub(super) async fn some(ids: &[RecId], txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let recs = repo::rec::with_ancestors(ids, txn, ctx).await?;
        Self::of(recs, txn, ctx).await
    }

    /// Everything in the whole recordings that these are, or are part of.
    pub(super) async fn whole(ids: &[RecId], txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let recs = repo::rec::whole(ids, txn, ctx).await?;
        Self::of(recs, txn, ctx).await
    }

    async fn of(recs: Vec<RecRow>, txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let ids: Vec<_> = recs.iter().map(|rec| rec.id).collect();
        let taggings = repo::tagging::of(&ids, txn, ctx).await?;
        let played: Vec<_> = recs.iter().flat_map(|rec| &rec.works).copied().collect();
        let works = Works::some(&played, txn, ctx).await?;
        Self::new(recs, taggings, works, txn, ctx).await
    }

    async fn new(
        mut recs: Vec<RecRow>,
        taggings: Taggings<RecId>,
        works: Works,
        txn: &LibReadTxn,
        ctx: &Ctx,
    ) -> Result<Self> {
        recs.sort_by_key(|rec| rec.position);
        let mut inside: HashMap<_, Vec<_>> = HashMap::new();
        for rec in &recs {
            if let Some(parent) = rec.parent_id {
                inside.entry(parent).or_default().push(rec.id);
            }
        }
        Ok(Self {
            by_id: recs.into_iter().map(|rec| (rec.id, rec)).collect(),
            inside,
            taggings,
            works,
            attrs: repo::attr::all(txn, ctx).await?,
        })
    }

    pub(super) fn get(&self, id: RecId) -> Option<&RecRow> {
        self.by_id.get(&id)
    }

    /// If it's a track.
    pub(super) fn file(&self, id: RecId) -> Option<&FileRow> {
        self.get(id)?.file.as_ref()
    }

    /// From this one up to the top.
    fn up(&self, id: RecId) -> impl Iterator<Item = &RecRow> {
        std::iter::successors(self.get(id), |rec| self.get(rec.parent_id?))
    }

    /// Those with a name, from the top down to this one.
    pub(super) fn path(&self, id: Option<RecId>) -> Vec<RecRef> {
        let named = id.into_iter().flat_map(|id| self.up(id)).filter_map(|rec| {
            let name = rec.name.clone()?;
            Some(RecRef { id: rec.id, name })
        });
        let mut path: Vec<_> = named.collect();
        path.reverse();
        path
    }

    /// Whether it's this one, or anywhere in it.
    pub(super) fn is_in(&self, id: RecId, other: RecId) -> bool {
        self.up(id).any(|rec| rec.id == other)
    }

    /// Only right for one that we have all the parts of, so not after `some`.
    fn kind(&self, id: RecId) -> RecKind {
        let below = self.get(id).is_some_and(|rec| rec.parent_id.is_some());
        if self.file(id).is_some() {
            RecKind::Track
        } else if below && !self.inside.contains_key(&id) {
            RecKind::MissingTrack
        } else {
            RecKind::Set
        }
    }

    /// All the tracks in it that can be played, in order. Only itself, if it is one.
    pub(super) fn tracks(&self, id: RecId) -> Vec<RecId> {
        let mut tracks = self.tracks_and_missing(id);
        tracks.retain(|id| self.file(*id).is_some());
        tracks
    }

    /// The same, with those whose file is missing.
    pub(super) fn tracks_and_missing(&self, id: RecId) -> Vec<RecId> {
        if self.kind(id) != RecKind::Set {
            return vec![id];
        }
        let inside = self.inside.get(&id).into_iter().flatten();
        inside.flat_map(|id| self.tracks_and_missing(*id)).collect()
    }

    /// The recording that a track's performance is in. A track that's part of nothing is its own.
    pub(super) fn performance(&self, track: RecId) -> RecId {
        let parent = self.get(track).and_then(|rec| rec.parent_id);
        parent.unwrap_or(track)
    }

    /// Who plays all of these tracks, or else the closest name above the first.
    pub(super) fn performance_name(&self, tracks: &[RecId]) -> String {
        let by = self.by(tracks);
        if !by.is_empty() {
            return by;
        }
        let above = tracks.first().map(|id| self.path(Some(*id)));
        let closest = above.and_then(|mut path| path.pop());
        closest.map(|rec| rec.name).unwrap_or_default()
    }

    /// What all the tracks in it play.
    fn plays(&self, id: RecId) -> Vec<WorkId> {
        let tracks = self.tracks_and_missing(id);
        let works = tracks.iter().flat_map(|id| &self.by_id[id].works);
        works.copied().collect()
    }

    /// Everything that's true of it: first what's said about it, and then what it inherits, from the
    /// closest thing up. Of an attribute with a single value, only the closest counts.
    fn said(&self, id: RecId) -> Vec<&Tagging> {
        let mut said: Vec<&Tagging> = Vec::new();
        for (n, rec) in self.up(id).enumerate() {
            let below = said.len();
            for tagging in self.taggings.get(&rec.id).into_iter().flatten() {
                let attr = tagging.attr.as_deref();
                let single = attr
                    .and_then(|slug| self.attrs.get(slug))
                    .is_some_and(|a| a.single);
                let known = said[..below].iter().any(|other| {
                    let same = other.tag.as_ref().map(|tag| tag.id)
                        == tagging.tag.as_ref().map(|tag| tag.id)
                        && other.value == tagging.value;
                    other.attr == tagging.attr && (single || same)
                });
                if n == 0 || !known && self.attrs.inherits(tagging) {
                    said.push(tagging);
                }
            }
        }
        said
    }

    /// The people and groups in what's said, in the order of the attributes.
    fn people<'a>(&self, said: &mut [&'a Tagging]) -> Vec<&'a Tag> {
        said.sort_by_key(|tagging| self.attrs.position(tagging.attr.as_deref()));
        let mut people: Vec<&Tag> = Vec::new();
        for tag in said.iter().filter_map(|tagging| tagging.tag.as_ref()) {
            let performs = matches!(tag.kind.as_deref(), Some("person" | "group"));
            if performs && !people.iter().any(|other| other.id == tag.id) {
                people.push(tag);
            }
        }
        people
    }

    /// Who's said to perform it, on itself or on what it's part of.
    pub(super) fn performers(&self, id: RecId) -> Vec<&Tag> {
        self.people(&mut self.said(id))
    }

    /// Who performs all of it, and when. We may not know that of what's missing, so it only counts if
    /// there's nothing else.
    fn by_all_of(&self, id: RecId) -> String {
        let tracks = self.tracks(id);
        self.by(&if tracks.is_empty() {
            self.tracks_and_missing(id)
        } else {
            tracks
        })
    }

    /// Who performs all of these tracks, and when, as far as it's the same for all of them.
    fn by(&self, tracks: &[RecId]) -> String {
        let mut all = tracks.iter().map(|id| {
            let mut said = self.said(*id);
            said.retain(|tagging| self.attrs.inherits(tagging));
            said
        });
        let Some(mut same) = all.next() else {
            return String::new();
        };
        let mut people = self.people(&mut same);
        let recorded = |said: &[&Tagging]| {
            let date = said.iter().find(|t| t.attr.as_deref() == Some(RECORDED));
            date.and_then(|t| t.value.as_ref()?.get(..4).map(String::from))
        };
        let mut year = recorded(&same);
        for said in all {
            people.retain(|tag| {
                let tags = said.iter().filter_map(|tagging| tagging.tag.as_ref());
                tags.into_iter().any(|other| other.id == tag.id)
            });
            year = year.filter(|year| recorded(&said).as_ref() == Some(year));
        }
        let names: Vec<_> = people.iter().map(|tag| tag.name.as_str()).collect();
        let mut by = names[..names.len().min(MOST)].join(" / ");
        if names.len() > MOST {
            by += " and others";
        }
        by.extend(
            year.filter(|_| !names.is_empty())
                .map(|year| format!(", {year}")),
        );
        by
    }

    /// The variants that all of these tracks are.
    fn variants(&self, tracks: &[RecId]) -> Vec<Tag> {
        let mut all = tracks.iter().map(|id| {
            let tags = self.said(*id).into_iter().filter(|t| t.attr.is_none());
            let tags = tags.filter_map(|tagging| tagging.tag.as_ref());
            tags.filter(|tag| tag.kind.as_deref() == Some(VARIANT))
                .collect::<Vec<_>>()
        });
        let mut same = all.next().unwrap_or_default();
        for tags in all {
            same.retain(|tag| tags.iter().any(|other| other.id == tag.id));
        }
        same.into_iter().cloned().collect()
    }

    pub(super) fn name(&self, id: RecId) -> String {
        let Some(rec) = self.get(id) else {
            return String::new();
        };
        if let Some(name) = &rec.name {
            return name.clone();
        }
        let works = self.works.common(&self.plays(id));
        let works: Vec<_> = works
            .iter()
            .map(|id| self.works.info_path(*id).name)
            .collect();
        if !works.is_empty() {
            return works.join(" / ");
        }
        let file = self.tracks(id).first().and_then(|id| self.file(*id));
        file.map(|file| file.title.clone()).unwrap_or_default()
    }

    fn duration_ms(&self, id: RecId) -> Option<i64> {
        let tracks = self.tracks(id);
        let known = tracks.iter().map(|id| self.file(*id)?.duration_ms);
        known.sum::<Option<_>>().filter(|_| !tracks.is_empty())
    }

    fn info(&self, id: RecId) -> RecInfo {
        RecInfo {
            id,
            kind: self.kind(id),
            name: self.name(id),
            by: self.by_all_of(id),
            path: self.path(self.get(id).and_then(|rec| rec.parent_id)),
            taggings: self.taggings.get(&id).cloned().unwrap_or_default(),
            title: self.file(id).map(|file| file.title.clone()),
            duration_ms: self.duration_ms(id),
        }
    }

    fn parts(&self, id: RecId) -> Vec<RecPart> {
        let inside = self.inside.get(&id).into_iter().flatten();
        let part = |id: &RecId| {
            let works = self.works.common(&self.plays(*id));
            let kind = self.kind(*id);
            let works = match kind {
                RecKind::Set => &works,
                RecKind::Track | RecKind::MissingTrack => &self.by_id[id].works,
            };
            RecPart {
                id: *id,
                kind,
                name: self.name(*id),
                by: self.by_all_of(*id),
                taggings: self.taggings.get(id).cloned().unwrap_or_default(),
                title: self.file(*id).map(|file| file.title.clone()),
                duration_ms: self.duration_ms(*id),
                works: works.iter().map(|id| self.works.info_path(*id)).collect(),
                parts: self.parts(*id),
            }
        };
        inside.map(part).collect()
    }

    /// What a search looks through: all that's true of it, what's said about anything in it, and what it
    /// plays.
    fn text(&self, id: RecId) -> String {
        let mut text = vec![self.name(id)];
        for rec in self.up(id).skip(1) {
            text.extend(rec.name.clone());
            text.push(
                self.attrs
                    .text(self.taggings.get(&rec.id).map_or(&[], |all| all)),
            );
        }
        self.text_inside(id, &mut text);
        let works = self.works.common(&self.plays(id));
        text.extend(works.iter().map(|work| self.works.text(*work)));
        text.join(" ")
    }

    fn text_inside(&self, id: RecId, text: &mut Vec<String>) {
        if let Some(taggings) = self.taggings.get(&id) {
            text.push(self.attrs.text(taggings));
        }
        for inside in self.inside.get(&id).into_iter().flatten() {
            text.extend(self.by_id[inside].name.clone());
            self.text_inside(*inside, text);
        }
    }

    /// By the top one, and place in it.
    pub(super) fn sort_key(&self, id: RecId) -> String {
        let mut path: Vec<_> = self.up(id).collect();
        path.reverse();
        let mut key = String::new();
        for rec in path {
            match rec.position {
                None => {
                    let name = rec.name.as_deref().unwrap_or_default();
                    let said = self.taggings.get(&rec.id).map_or(&[][..], |all| all);
                    let shown = self.attrs.sort_key(NodeKind::Rec, said);
                    key += &format!("{}\t{shown}{}", sort_key(name), rec.id);
                }
                Some(position) => key += &format!("\t{position:08}"),
            }
        }
        key
    }
}
