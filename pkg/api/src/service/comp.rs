//! Compositions. One without a parent is a work, and the others are parts of it.

use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::model::{Comp, CompId, LibraryId, Tag, TagId, Tagging};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::repo::tagging::Taggings;
use crate::text::{Query, sort_key};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CompRef {
    pub id: CompId,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CompInfo {
    pub id: CompId,
    pub name: String,
    /// What it's part of, from the work down. Empty if it is a work.
    pub path: Vec<CompRef>,
    /// Its own, or else those of what it's part of.
    pub composers: Vec<Tag>,
    /// When it was composed: 1970, 1970-03 or 1970-03-26. Its own, or else that of what it's part of.
    #[schema(required)]
    pub composed: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CompDetail {
    #[serde(flatten)]
    pub info: CompInfo,
    #[schema(required)]
    pub notes: Option<String>,
    /// What's said about it. What's said about the work it's part of isn't repeated here.
    pub taggings: Vec<Tagging>,
    /// Its parts, in order, without their own parts.
    pub parts: Vec<CompInfo>,
}

/// What to look for.
#[derive(Default)]
pub struct CompFilter {
    /// Words from its name, its composers, its numbers, or the names of what it's part of.
    pub q: String,
    /// Has this tag, or one that implies it...
    pub tag_id: Option<TagId>,
    /// ...with this attr. Empty for tags without one.
    pub attr: Option<String>,
}

/// By composer, and then by name. Parts are only found by their own name or tags, not when only the
/// work matches.
pub async fn search(
    library: LibraryId,
    filter: CompFilter,
    page: PageRef,
    ctx: &Ctx,
) -> Result<Paged<CompInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let (comps, tagged) = match filter.tag_id {
        Some(tag) => {
            let tagged = repo::tagging::nodes("cmp", tag, filter.attr, &txn, ctx).await?;
            let comps = Comps::some(&tagged, &txn, ctx).await?;
            (comps, Some(HashSet::<CompId>::from_iter(tagged)))
        }
        None => (Comps::all(&txn, ctx).await?, None),
    };
    let q = Query::new(&filter.q);
    let found = comps.by_id.values().filter(|comp| match &tagged {
        Some(tagged) => tagged.contains(&comp.id) && q.all_in(&comps.text(comp.id)),
        None if comp.parent_id.is_none() => q.all_in(&comps.text(comp.id)),
        None => !q.is_empty() && q.any_in(&comp.name) && q.all_in(&comps.text(comp.id)),
    });
    let found = found.map(|comp| comp.id).collect();
    let page = page.sorted(found, |id| comps.sort_key(*id))?;
    Ok(Paged {
        records: page.records.iter().map(|id| comps.info(*id)).collect(),
        next_cursor: page.next_cursor,
    })
}

pub async fn get(library: LibraryId, id: CompId, ctx: &Ctx) -> Result<CompDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let parts = repo::comp::parts(id, &txn, ctx).await?;
    let needed: Vec<_> = parts.iter().copied().chain([id]).collect();
    let mut comps = Comps::some(&needed, &txn, ctx).await?;
    let comp = comps.by_id.get(&id).ok_or(Error::NotFound("composition"))?;
    Ok(CompDetail {
        info: comps.info(id),
        notes: comp.notes.clone(),
        parts: parts.iter().map(|part| comps.info(*part)).collect(),
        taggings: comps.taggings.remove(&id).unwrap_or_default(),
    })
}

/// Comps, all that they're part of, and what's said about them.
pub(super) struct Comps {
    by_id: HashMap<CompId, Comp>,
    taggings: Taggings<CompId>,
}

impl Comps {
    /// Takes about a quarter of a second in a library of 100,000 tracks, so get only some if possible.
    pub(super) async fn all(txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let all = repo::comp::all(txn, ctx).await?;
        Ok(Self {
            by_id: all.into_iter().map(|comp| (comp.id, comp)).collect(),
            taggings: repo::tagging::of_all("cmp", txn, ctx).await?,
        })
    }

    pub(super) async fn some(ids: &[CompId], txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let found = repo::comp::with_ancestors(ids, txn, ctx).await?;
        let found_ids: Vec<_> = found.iter().map(|comp| comp.id).collect();
        Ok(Self {
            by_id: found.into_iter().map(|comp| (comp.id, comp)).collect(),
            taggings: repo::tagging::of(&found_ids, txn, ctx).await?,
        })
    }

    /// From the work down to this one. Empty if there's no such comp.
    pub(super) fn path(&self, id: CompId) -> Vec<&Comp> {
        let mut path = Vec::new();
        let mut next = Some(id);
        while let Some(comp) = next.and_then(|id| self.by_id.get(&id)) {
            path.push(comp);
            next = comp.parent_id;
        }
        path.reverse();
        path
    }

    /// The smallest comps that have all of these in them, one for each work.
    pub(super) fn common(&self, ids: &[CompId]) -> Vec<CompId> {
        let mut common: Vec<Vec<CompId>> = Vec::new();
        for id in ids {
            let path: Vec<_> = self.path(*id).iter().map(|comp| comp.id).collect();
            match common
                .iter_mut()
                .find(|other| other.first() == path.first())
            {
                Some(other) => {
                    let same = other.iter().zip(&path).take_while(|(a, b)| a == b).count();
                    other.truncate(same);
                }
                None => common.push(path),
            }
        }
        common
            .iter()
            .filter_map(|path| path.last().copied())
            .collect()
    }

    pub(super) fn info(&self, id: CompId) -> CompInfo {
        let mut path = self.path(id);
        let composed = self.closest(&path, "composed");
        let composers = self.closest(&path, "composer");
        let comp = path.pop();
        CompInfo {
            id,
            name: comp.map(|comp| comp.name.clone()).unwrap_or_default(),
            path: path
                .iter()
                .map(|comp| CompRef {
                    id: comp.id,
                    name: comp.name.clone(),
                })
                .collect(),
            composers: composers.iter().filter_map(|t| t.tag.clone()).collect(),
            composed: composed.first().and_then(|t| t.value.clone()),
        }
    }

    fn closest(&self, path: &[&Comp], attr: &str) -> Vec<&Tagging> {
        let with_attr = |comp: &&Comp| -> Vec<&Tagging> {
            let all = self.taggings.get(&comp.id).into_iter().flatten();
            all.filter(|t| t.attr.as_deref() == Some(attr)).collect()
        };
        let found = path.iter().rev().map(with_attr);
        found
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default()
    }

    /// What a search looks through.
    pub(super) fn text(&self, id: CompId) -> String {
        let mut text = String::new();
        for comp in self.path(id) {
            text += &comp.name;
            for tagging in self.taggings.get(&comp.id).into_iter().flatten() {
                let word = match (tagging.attr.as_deref(), &tagging.tag, &tagging.value) {
                    (Some("composer"), Some(tag), _) => &tag.name,
                    (Some("nickname" | "opus_no" | "catalog_no"), _, Some(value)) => value,
                    _ => continue,
                };
                text += " ";
                text += word;
            }
            text += " ";
        }
        text
    }

    /// By composer, work, and place in the work. What has no composer is last.
    pub(super) fn sort_key(&self, id: CompId) -> String {
        let path = self.path(id);
        let composers = self.closest(&path, "composer");
        let composer = composers.first().and_then(|t| t.tag.as_ref());
        let mut key = composer.map_or("~".into(), super::tag::sort_key);
        for comp in path {
            match comp.position {
                None => key += &format!("\t{}\t{}", sort_key(&comp.name), comp.id),
                Some(position) => key += &format!("\t{position:08}"),
            }
        }
        key
    }
}
