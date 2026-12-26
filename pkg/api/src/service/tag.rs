//! Tags: people, genres, keys, and anything else there is to say about music.

use crate::attr::tag_sort_key as sort_key;
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::model::{LibraryId, Tag, TagId, Tagging};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::text::Query;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct TagInfo {
    #[serde(flatten)]
    pub tag: Tag,
    /// What's said about the tag itself, such as when a person was born.
    pub taggings: Vec<Tagging>,
    /// How many compositions, recordings and releases have it, or a tag that implies it. If an attr was asked
    /// for, only those that have it with that.
    pub uses: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TagDetail {
    #[serde(flatten)]
    pub tag: Tag,
    /// What's said about the tag itself, such as when a person was born.
    pub taggings: Vec<Tagging>,
    /// The broader tags that it implies, directly.
    pub implies: Vec<Tag>,
    /// The narrower tags that imply it, directly.
    pub implied_by: Vec<Tag>,
    /// Where it's used, or a tag that implies it is.
    pub uses: Vec<TagUse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TagUse {
    pub on: TagUseOn,
    /// The slug of an attribute. Null for where it's simply true.
    #[schema(required)]
    pub attr: Option<String>,
    pub count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TagUseOn {
    Comp,
    Rec,
    Release,
}

/// What to look for.
#[derive(Default)]
pub struct TagFilter {
    /// Words from its name.
    pub q: String,
    /// Empty for tags without one.
    pub kind: Option<String>,
    /// Is used with this attr: `composer`.
    pub attr: Option<String>,
}

/// In alphabetical order, people by their last names.
pub async fn search(
    library: LibraryId,
    filter: TagFilter,
    page: PageRef,
    ctx: &Ctx,
) -> Result<Paged<TagInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let mut all = repo::tag::uses(filter.attr, &txn, ctx).await?;
    let q = Query::new(&filter.q);
    all.retain(|(tag, _)| {
        let kind = tag.kind.as_deref().unwrap_or("");
        filter.kind.as_ref().is_none_or(|k| k == kind) && q.all_in(&tag.name)
    });
    let page = page.sorted(all, |(tag, _)| format!("{}\t{}", sort_key(tag), tag.id))?;
    let ids: Vec<_> = page.records.iter().map(|(tag, _)| tag.id).collect();
    let mut taggings = repo::tagging::of(&ids, &txn, ctx).await?;
    let info = |(tag, uses): (Tag, i64)| TagInfo {
        taggings: taggings.remove(&tag.id).unwrap_or_default(),
        tag,
        uses,
    };
    Ok(Paged {
        records: page.records.into_iter().map(info).collect(),
        next_cursor: page.next_cursor,
    })
}

pub async fn get(library: LibraryId, id: TagId, ctx: &Ctx) -> Result<TagDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let tag = repo::tag::get(id, &txn, ctx).await?;
    let mut taggings = repo::tagging::of(&[id], &txn, ctx).await?;
    let mut implies = repo::tag::implied_by(id, &txn, ctx).await?;
    let mut implied_by = repo::tag::implying(id, &txn, ctx).await?;
    implies.sort_by_cached_key(sort_key);
    implied_by.sort_by_cached_key(sort_key);
    let mut uses = repo::tagging::count(id, &txn, ctx).await?;
    let attrs = repo::attr::all(&txn, ctx).await?;
    uses.sort_by_key(|(node, attr, _)| (node.clone(), attrs.position(attr.as_deref())));
    Ok(TagDetail {
        tag: tag.ok_or(Error::NotFound("tag"))?,
        taggings: taggings.remove(&id).unwrap_or_default(),
        implies,
        implied_by,
        uses: uses
            .into_iter()
            .filter_map(|(node, attr, count)| {
                let on = match node.as_str() {
                    "cmp" => TagUseOn::Comp,
                    "rec" => TagUseOn::Rec,
                    "rel" => TagUseOn::Release,
                    _ => return None,
                };
                Some(TagUse { on, attr, count })
            })
            .collect(),
    })
}
