//! Works. One without a parent is a whole work, and any other is a work part.

use crate::attr::{Attrs, COMPOSER, tag_sort_key};
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::model::{LibraryId, Tag, TagId, Tagging, Work, WorkId};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::repo::tagging::Taggings;
use crate::service::rec::WorkRec;
use crate::text::{Query, sort_key};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorkRef {
    pub id: WorkId,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorkInfo {
    pub id: WorkId,
    pub name: String,
    /// What it's part of, from the whole work down. Empty if it is one.
    pub path: Vec<WorkRef>,
    /// What's said about it. What's said about the work it's part of isn't repeated here.
    pub taggings: Vec<Tagging>,
    /// For attributes that lists show, and that it has nothing for: what's said about the closest thing
    /// that it's part of.
    pub inherited: Vec<Tagging>,
}

/// A work, and where it is.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorkPath {
    pub id: WorkId,
    pub name: String,
    /// What it's part of, from the whole work down. Empty if it is one.
    pub path: Vec<WorkRef>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkDetail {
    #[serde(flatten)]
    pub info: WorkInfo,
    #[schema(required)]
    pub notes: Option<String>,
    /// Its parts, in order.
    pub parts: Vec<Part>,
    /// The performances of any of it, with the longest first.
    pub recs: Vec<WorkRec>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Part {
    pub id: WorkId,
    pub name: String,
    /// What's said about it that isn't also true of what it's part of.
    pub taggings: Vec<Tagging>,
    /// Its own parts, in order.
    #[schema(no_recursion)]
    pub parts: Vec<Part>,
}

/// What to look for.
#[derive(Default)]
pub struct WorkFilter {
    /// Words from its name, its tags, its searchable attributes, or those of what it's part of.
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
    filter: WorkFilter,
    page: PageRef,
    ctx: &Ctx,
) -> Result<Paged<WorkInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let (works, tagged) = match filter.tag_id {
        Some(tag) => {
            let tagged = repo::tagging::nodes("wrk", tag, filter.attr, &txn, ctx).await?;
            let works = Works::some(&tagged, &txn, ctx).await?;
            (works, Some(HashSet::<WorkId>::from_iter(tagged)))
        }
        None => (Works::all(&txn, ctx).await?, None),
    };
    let q = Query::new(&filter.q);
    let found = works.by_id.values().filter(|work| match &tagged {
        Some(tagged) => tagged.contains(&work.id) && q.all_in(&works.text(work.id)),
        None if work.parent_id.is_none() => q.all_in(&works.text(work.id)),
        None => !q.is_empty() && q.any_in(&work.name) && q.all_in(&works.text(work.id)),
    });
    let found = found.map(|work| work.id).collect();
    let page = page.sorted(found, |id| works.sort_key(*id))?;
    Ok(Paged {
        records: page.records.iter().map(|id| works.info(*id)).collect(),
        next_cursor: page.next_cursor,
    })
}

pub async fn get(library: LibraryId, id: WorkId, ctx: &Ctx) -> Result<WorkDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let needed = repo::work::with_parts(id, &txn, ctx).await?;
    let works = Works::some(&needed, &txn, ctx).await?;
    let work = works.by_id.get(&id).ok_or(Error::NotFound("work"))?;
    Ok(WorkDetail {
        info: works.info(id),
        notes: work.notes.clone(),
        parts: works.parts(id),
        recs: super::rec::of_work(id, &txn, ctx).await?,
    })
}

/// Works, all that they're part of, and what's said about them.
pub(super) struct Works {
    by_id: HashMap<WorkId, Work>,
    taggings: Taggings<WorkId>,
    attrs: Attrs,
}

impl Works {
    /// Takes about a quarter of a second in a library of 100,000 tracks, so get only some if possible.
    pub(super) async fn all(txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let all = repo::work::all(txn, ctx).await?;
        Ok(Self {
            by_id: all.into_iter().map(|work| (work.id, work)).collect(),
            taggings: repo::tagging::of_all("wrk", txn, ctx).await?,
            attrs: repo::attr::all(txn, ctx).await?,
        })
    }

    pub(super) async fn some(ids: &[WorkId], txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let found = repo::work::with_ancestors(ids, txn, ctx).await?;
        let found_ids: Vec<_> = found.iter().map(|work| work.id).collect();
        Ok(Self {
            by_id: found.into_iter().map(|work| (work.id, work)).collect(),
            taggings: repo::tagging::of(&found_ids, txn, ctx).await?,
            attrs: repo::attr::all(txn, ctx).await?,
        })
    }

    /// From the whole work down to this one. Empty if there's no such work.
    pub(super) fn path(&self, id: WorkId) -> Vec<&Work> {
        let mut path = Vec::new();
        let mut next = Some(id);
        while let Some(work) = next.and_then(|id| self.by_id.get(&id)) {
            path.push(work);
            next = work.parent_id;
        }
        path.reverse();
        path
    }

    /// The smallest works that have all of these in them, one for each whole work.
    pub(super) fn common(&self, ids: &[WorkId]) -> Vec<WorkId> {
        let mut common: Vec<Vec<WorkId>> = Vec::new();
        for id in ids {
            let path: Vec<_> = self.path(*id).iter().map(|work| work.id).collect();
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

    /// Those that aren't in any of the others, in the order of lists.
    pub(super) fn outermost(&self, ids: &[WorkId]) -> Vec<WorkId> {
        let inside = |id: &WorkId| {
            let path = self.path(*id);
            let above = path.iter().rev().skip(1);
            above.into_iter().any(|work| ids.contains(&work.id))
        };
        let mut found: Vec<_> = ids.iter().copied().filter(|id| !inside(id)).collect();
        found.sort_by_cached_key(|id| self.sort_key(*id));
        found
    }

    pub(super) fn info(&self, id: WorkId) -> WorkInfo {
        let mut above = self.path(id);
        above.pop();
        let taggings = self.taggings.get(&id).cloned().unwrap_or_default();
        let mut inherited: Vec<Tagging> = Vec::new();
        for attr in &self.attrs.0 {
            let own = taggings.iter().any(|t| t.attr.as_ref() == Some(&attr.slug));
            if !own && self.attrs.in_lists(&attr.slug) {
                inherited.extend(self.closest(&above, &attr.slug).into_iter().cloned());
            }
        }
        let WorkPath { id, name, path } = self.info_path(id);
        WorkInfo {
            id,
            name,
            path,
            taggings,
            inherited,
        }
    }

    pub(super) fn info_path(&self, id: WorkId) -> WorkPath {
        let mut path = self.path(id);
        let work = path.pop();
        let above = path.iter().map(|work| WorkRef {
            id: work.id,
            name: work.name.clone(),
        });
        WorkPath {
            id,
            name: work.map(|work| work.name.clone()).unwrap_or_default(),
            path: above.collect(),
        }
    }

    /// The parts of this one, and theirs, as far as they're here.
    fn parts(&self, id: WorkId) -> Vec<Part> {
        let mut by_parent: HashMap<WorkId, Vec<&Work>> = HashMap::new();
        for work in self.by_id.values() {
            if let Some(parent) = work.parent_id {
                by_parent.entry(parent).or_default().push(work);
            }
        }
        for parts in by_parent.values_mut() {
            parts.sort_by_key(|work| work.position);
        }
        self.parts_from(id, &by_parent)
    }

    fn parts_from(&self, id: WorkId, by_parent: &HashMap<WorkId, Vec<&Work>>) -> Vec<Part> {
        let parts = by_parent.get(&id).into_iter().flatten();
        let part = |work: &&Work| Part {
            id: work.id,
            name: work.name.clone(),
            taggings: self.not_inherited(work.id),
            parts: self.parts_from(work.id, by_parent),
        };
        parts.map(part).collect()
    }

    /// Its taggings, without those that say the same as what it's part of. An attr is compared as a
    /// whole: if one of two composers is gone, that's a difference.
    fn not_inherited(&self, id: WorkId) -> Vec<Tagging> {
        let mut above = self.path(id);
        above.pop();
        let said = |t: &Tagging| (t.tag.as_ref().map(|tag| tag.id), t.value.clone());
        let own: Vec<_> = self.taggings.get(&id).into_iter().flatten().collect();
        let differs = |tagging: &&&Tagging| match tagging.attr.as_deref() {
            Some(attr) => {
                let mine = own.iter().filter(|t| t.attr.as_deref() == Some(attr));
                let mine: HashSet<_> = mine.map(|t| said(t)).collect();
                let theirs = self.closest(&above, attr);
                mine != theirs.into_iter().map(said).collect()
            }
            None => {
                let mut theirs = above
                    .iter()
                    .filter_map(|work| self.taggings.get(&work.id))
                    .flatten();
                !theirs.any(|t| t.attr.is_none() && said(t) == said(tagging))
            }
        };
        own.iter().filter(differs).map(|t| (*t).clone()).collect()
    }

    /// Its own, or else of the closest thing it's part of.
    pub(super) fn composers(&self, id: WorkId) -> impl Iterator<Item = &Tag> {
        let said = self.closest(&self.path(id), COMPOSER);
        said.into_iter().filter_map(|tagging| tagging.tag.as_ref())
    }

    fn closest(&self, path: &[&Work], attr: &str) -> Vec<&Tagging> {
        let with_attr = |work: &&Work| -> Vec<&Tagging> {
            let all = self.taggings.get(&work.id).into_iter().flatten();
            all.filter(|t| t.attr.as_deref() == Some(attr)).collect()
        };
        let found = path.iter().rev().map(with_attr);
        found
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default()
    }

    /// What a search looks through.
    pub(super) fn text(&self, id: WorkId) -> String {
        let mut text = String::new();
        for work in self.path(id) {
            text += &work.name;
            text += " ";
            text += &self
                .attrs
                .text(self.taggings.get(&work.id).map_or(&[], |all| all));
            text += " ";
        }
        text
    }

    /// By composer, whole work, and place in it. What has no composer is last.
    pub(super) fn sort_key(&self, id: WorkId) -> String {
        let path = self.path(id);
        let composers = self.closest(&path, COMPOSER);
        let composer = composers.first().and_then(|t| t.tag.as_ref());
        let mut key = composer.map_or("~".into(), tag_sort_key);
        for work in path {
            match work.position {
                None => key += &format!("\t{}\t{}", sort_key(&work.name), work.id),
                Some(position) => key += &format!("\t{position:08}"),
            }
        }
        key
    }
}
