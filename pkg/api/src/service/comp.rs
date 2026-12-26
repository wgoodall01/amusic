//! Compositions. One without a parent is a work, and the others are parts of it.

use crate::attr::{Attrs, COMPOSER, tag_sort_key};
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::model::{Comp, CompId, LibraryId, TagId, Tagging};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::repo::tagging::Taggings;
use crate::service::rec::CompRec;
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
    /// What's said about it. What's said about the work it's part of isn't repeated here.
    pub taggings: Vec<Tagging>,
    /// For attributes that lists show, and that it has nothing for: what's said about the closest thing
    /// that it's part of.
    pub inherited: Vec<Tagging>,
}

/// A composition, and where it is.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CompPath {
    pub id: CompId,
    pub name: String,
    /// What it's part of, from the work down. Empty if it is a work.
    pub path: Vec<CompRef>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CompDetail {
    #[serde(flatten)]
    pub info: CompInfo,
    #[schema(required)]
    pub notes: Option<String>,
    /// Its parts, in order.
    pub parts: Vec<Part>,
    /// The recordings that have any of it, with the longest first.
    pub recs: Vec<CompRec>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Part {
    pub id: CompId,
    pub name: String,
    /// What's said about it that isn't also true of what it's part of.
    pub taggings: Vec<Tagging>,
    /// Its own parts, in order.
    #[schema(no_recursion)]
    pub parts: Vec<Part>,
}

/// What to look for.
#[derive(Default)]
pub struct CompFilter {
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
    let needed = repo::comp::with_parts(id, &txn, ctx).await?;
    let comps = Comps::some(&needed, &txn, ctx).await?;
    let comp = comps.by_id.get(&id).ok_or(Error::NotFound("composition"))?;
    Ok(CompDetail {
        info: comps.info(id),
        notes: comp.notes.clone(),
        parts: comps.parts(id),
        recs: super::rec::of_comp(id, &needed, &txn, ctx).await?,
    })
}

/// Comps, all that they're part of, and what's said about them.
pub(super) struct Comps {
    by_id: HashMap<CompId, Comp>,
    taggings: Taggings<CompId>,
    attrs: Attrs,
}

impl Comps {
    /// Takes about a quarter of a second in a library of 100,000 tracks, so get only some if possible.
    pub(super) async fn all(txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let all = repo::comp::all(txn, ctx).await?;
        Ok(Self {
            by_id: all.into_iter().map(|comp| (comp.id, comp)).collect(),
            taggings: repo::tagging::of_all("cmp", txn, ctx).await?,
            attrs: repo::attr::all(txn, ctx).await?,
        })
    }

    pub(super) async fn some(ids: &[CompId], txn: &LibReadTxn, ctx: &Ctx) -> Result<Self> {
        let found = repo::comp::with_ancestors(ids, txn, ctx).await?;
        let found_ids: Vec<_> = found.iter().map(|comp| comp.id).collect();
        Ok(Self {
            by_id: found.into_iter().map(|comp| (comp.id, comp)).collect(),
            taggings: repo::tagging::of(&found_ids, txn, ctx).await?,
            attrs: repo::attr::all(txn, ctx).await?,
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

    /// Those that aren't in any of the others, in the order of lists.
    pub(super) fn outermost(&self, ids: &[CompId]) -> Vec<CompId> {
        let inside = |id: &CompId| {
            let path = self.path(*id);
            let above = path.iter().rev().skip(1);
            above.into_iter().any(|comp| ids.contains(&comp.id))
        };
        let mut found: Vec<_> = ids.iter().copied().filter(|id| !inside(id)).collect();
        found.sort_by_cached_key(|id| self.sort_key(*id));
        found
    }

    pub(super) fn info(&self, id: CompId) -> CompInfo {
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
        let CompPath { id, name, path } = self.info_path(id);
        CompInfo {
            id,
            name,
            path,
            taggings,
            inherited,
        }
    }

    pub(super) fn info_path(&self, id: CompId) -> CompPath {
        let mut path = self.path(id);
        let comp = path.pop();
        let above = path.iter().map(|comp| CompRef {
            id: comp.id,
            name: comp.name.clone(),
        });
        CompPath {
            id,
            name: comp.map(|comp| comp.name.clone()).unwrap_or_default(),
            path: above.collect(),
        }
    }

    /// The parts of this one, and theirs, as far as they're here.
    fn parts(&self, id: CompId) -> Vec<Part> {
        let mut by_parent: HashMap<CompId, Vec<&Comp>> = HashMap::new();
        for comp in self.by_id.values() {
            if let Some(parent) = comp.parent_id {
                by_parent.entry(parent).or_default().push(comp);
            }
        }
        for parts in by_parent.values_mut() {
            parts.sort_by_key(|comp| comp.position);
        }
        self.parts_from(id, &by_parent)
    }

    fn parts_from(&self, id: CompId, by_parent: &HashMap<CompId, Vec<&Comp>>) -> Vec<Part> {
        let parts = by_parent.get(&id).into_iter().flatten();
        let part = |comp: &&Comp| Part {
            id: comp.id,
            name: comp.name.clone(),
            taggings: self.not_inherited(comp.id),
            parts: self.parts_from(comp.id, by_parent),
        };
        parts.map(part).collect()
    }

    /// Its taggings, without those that say the same as what it's part of. An attr is compared as a
    /// whole: if one of two composers is gone, that's a difference.
    fn not_inherited(&self, id: CompId) -> Vec<Tagging> {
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
                    .filter_map(|comp| self.taggings.get(&comp.id))
                    .flatten();
                !theirs.any(|t| t.attr.is_none() && said(t) == said(tagging))
            }
        };
        own.iter().filter(differs).map(|t| (*t).clone()).collect()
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
            text += " ";
            text += &self
                .attrs
                .text(self.taggings.get(&comp.id).map_or(&[], |all| all));
            text += " ";
        }
        text
    }

    /// By composer, work, and place in the work. What has no composer is last.
    pub(super) fn sort_key(&self, id: CompId) -> String {
        let path = self.path(id);
        let composers = self.closest(&path, COMPOSER);
        let composer = composers.first().and_then(|t| t.tag.as_ref());
        let mut key = composer.map_or("~".into(), tag_sort_key);
        for comp in path {
            match comp.position {
                None => key += &format!("\t{}\t{}", sort_key(&comp.name), comp.id),
                Some(position) => key += &format!("\t{position:08}"),
            }
        }
        key
    }
}
