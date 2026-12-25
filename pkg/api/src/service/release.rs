//! Releases: albums and such, with recordings on them.

use super::rec::{self, RecInfo};
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::model::{LibraryId, Release, ReleaseId, Tag, TagId, Tagging};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::text::{Query, sort_key};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ReleaseInfo {
    pub id: ReleaseId,
    pub name: String,
    /// Whose name is on it.
    pub artists: Vec<Tag>,
    /// When it came out: 1970, 1970-03 or 1970-03-26.
    #[schema(required)]
    pub released: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReleaseDetail {
    #[serde(flatten)]
    pub info: ReleaseInfo,
    #[schema(required)]
    pub notes: Option<String>,
    pub taggings: Vec<Tagging>,
    /// What's on it, in order.
    pub recs: Vec<RecInfo>,
}

/// What to look for.
#[derive(Default)]
pub struct ReleaseFilter {
    /// Words from its name or its tags.
    pub q: String,
    /// Has this tag, or one that implies it...
    pub tag_id: Option<TagId>,
    /// ...with this attr. Empty for tags without one.
    pub attr: Option<String>,
}

/// In alphabetical order, and then by date.
pub async fn search(
    library: LibraryId,
    filter: ReleaseFilter,
    page: PageRef,
    ctx: &Ctx,
) -> Result<Paged<ReleaseInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let only: Option<Vec<ReleaseId>> = match filter.tag_id {
        Some(tag) => Some(repo::tagging::nodes("rel", tag, filter.attr, &txn, ctx).await?),
        None => None,
    };
    let releases = repo::release::list(only.as_deref(), &txn, ctx).await?;
    let mut taggings = match &only {
        Some(only) => repo::tagging::of(only, &txn, ctx).await?,
        None => repo::tagging::of_all("rel", &txn, ctx).await?,
    };
    let q = Query::new(&filter.q);
    let mut found = Vec::new();
    for release in releases {
        let taggings = taggings.remove(&release.id).unwrap_or_default();
        let tags = taggings.iter().filter_map(|t| t.tag.as_ref());
        let mut text: Vec<_> = tags.map(|tag| tag.name.as_str()).collect();
        text.push(&release.name);
        if q.all_in(&text.join(" ")) {
            found.push(info(&release, &taggings));
        }
    }
    page.sorted(found, |release| {
        let released = release.released.as_deref().unwrap_or("~");
        format!("{}\t{released}\t{}", sort_key(&release.name), release.id)
    })
}

pub async fn get(library: LibraryId, id: ReleaseId, ctx: &Ctx) -> Result<ReleaseDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let release = repo::release::get(id, &txn, ctx).await?;
    let release = release.ok_or(Error::NotFound("release"))?;
    let mut taggings = repo::tagging::of(&[id], &txn, ctx).await?;
    let taggings = taggings.remove(&id).unwrap_or_default();
    let recs = repo::release::recs(id, &txn, ctx).await?;
    Ok(ReleaseDetail {
        info: info(&release, &taggings),
        notes: release.notes,
        taggings,
        recs: rec::infos(&recs, &txn, ctx).await?,
    })
}

fn info(release: &Release, taggings: &[Tagging]) -> ReleaseInfo {
    let with = |attr| {
        let all = taggings.iter();
        all.filter(move |t| t.attr.as_deref() == Some(attr))
    };
    ReleaseInfo {
        id: release.id,
        name: release.name.clone(),
        artists: with("artist").filter_map(|t| t.tag.clone()).collect(),
        released: with("released").find_map(|t| t.value.clone()),
    }
}
