//! Releases: albums and such, with recordings on them.

use super::rec::{self, RecInfo};
use crate::attr::NodeKind;
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::model::{LibraryId, Release, ReleaseId, TagId, Tagging};
use crate::page::{PageRef, Paged};
use crate::repo;
use crate::text::{Query, sort_key};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ReleaseInfo {
    pub id: ReleaseId,
    pub name: String,
    pub taggings: Vec<Tagging>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReleaseDetail {
    #[serde(flatten)]
    pub info: ReleaseInfo,
    #[schema(required)]
    pub notes: Option<String>,
    /// What's on it, in order.
    pub recs: Vec<RecInfo>,
}

/// What to look for.
#[derive(Default)]
pub struct ReleaseFilter {
    /// Words from its name, its tags, or its searchable attributes.
    pub q: String,
    /// Has this tag, or one that implies it...
    pub tag_id: Option<TagId>,
    /// ...with this attr. Empty for tags without one.
    pub attr: Option<String>,
}

/// In alphabetical order, and then by the attributes that lists show, such as the artist.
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
    let attrs = repo::attr::all(&txn, ctx).await?;
    let q = Query::new(&filter.q);
    let mut found = Vec::new();
    for release in releases {
        let taggings = taggings.remove(&release.id).unwrap_or_default();
        if q.all_in(&format!("{} {}", release.name, attrs.text(&taggings))) {
            found.push(info(&release, taggings));
        }
    }
    page.sorted(found, |release| {
        let shown = attrs.sort_key(NodeKind::Release, &release.taggings);
        format!("{}\t{shown}{}", sort_key(&release.name), release.id)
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
        info: info(&release, taggings),
        notes: release.notes,
        recs: rec::infos(&recs, &txn, ctx).await?,
    })
}

fn info(release: &Release, taggings: Vec<Tagging>) -> ReleaseInfo {
    ReleaseInfo {
        id: release.id,
        name: release.name.clone(),
        taggings,
    }
}
