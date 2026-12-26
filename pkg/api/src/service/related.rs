//! What the menu of a work or a recording leads to: "Go to Composer", and so on.

use super::rec::{Recs, performances};
use super::work::Works;
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::model::{LibraryId, RecId, Tag, WorkId};
use crate::repo;
use crate::service::rec::RecRef;
use serde::Serialize;
use utoipa::ToSchema;

/// What a work or a recording has to do with. Nothing is here twice.
#[derive(Debug, Default, Serialize, ToSchema)]
pub struct Related {
    /// For a recording, the whole works that it plays any of, in order. For a work part, its whole work.
    pub works: Vec<RelatedWork>,
    /// For a work, the recordings of any of it, with the longest first. For a recording, what it's
    /// directly part of.
    pub recs: Vec<RelatedRec>,
    /// Of the work and its parts, or of what the recording plays.
    pub composers: Vec<Tag>,
    /// The people and groups who perform any of it.
    pub artists: Vec<Tag>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RelatedWork {
    pub id: WorkId,
    pub name: String,
    /// For a recording: the one of the work's `recs` that this is, or that's in this.
    #[schema(required)]
    pub rec_id: Option<RecId>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RelatedRec {
    pub id: RecId,
    pub name: String,
    /// It, and what it's part of, from the top down. Those without a name aren't here.
    pub path: Vec<RecRef>,
}

impl Related {
    fn add_composers(&mut self, of: WorkId, works: &Works) {
        add_tags(&mut self.composers, works.composers(of));
    }
}

fn add_tags<'a>(to: &mut Vec<Tag>, tags: impl IntoIterator<Item = &'a Tag>) {
    for tag in tags {
        if !to.iter().any(|other| other.id == tag.id) {
            to.push(tag.clone());
        }
    }
}

pub async fn of_rec(library: LibraryId, id: RecId, ctx: &Ctx) -> Result<Related> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let recs = Recs::whole(&[id], &txn, ctx).await?;
    let rec = recs.get(id).ok_or(Error::NotFound("recording"))?;
    let mut related = Related::default();
    if let Some(parent) = rec.parent_id {
        related.recs.push(RelatedRec {
            id: parent,
            name: recs.name(parent),
            path: recs.path(Some(parent)),
        });
    }
    add_tags(&mut related.artists, recs.performers(id));
    for track in recs.tracks_and_missing(id) {
        add_tags(&mut related.artists, recs.performers(track));
        for played in recs.get(track).iter().flat_map(|track| &track.works) {
            related.add_composers(*played, &recs.works);
            let Some(whole) = recs.works.path(*played).first().copied() else {
                continue;
            };
            if !related.works.iter().any(|other| other.id == whole.id) {
                related.works.push(RelatedWork {
                    id: whole.id,
                    name: whole.name.clone(),
                    rec_id: Some(recs.performance(track)),
                });
            }
        }
    }
    Ok(related)
}

pub async fn of_work(library: LibraryId, id: WorkId, ctx: &Ctx) -> Result<Related> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let mut parts = repo::work::with_parts(id, &txn, ctx).await?;
    let works = Works::some(&parts, &txn, ctx).await?;
    let path = works.path(id);
    let whole = *path.first().ok_or(Error::NotFound("work"))?;
    let mut related = Related::default();
    if whole.id != id {
        related.works.push(RelatedWork {
            id: whole.id,
            name: whole.name.clone(),
            rec_id: None,
        });
    }
    parts.sort_by_cached_key(|part| works.sort_key(*part));
    related.add_composers(id, &works);
    for part in parts {
        related.add_composers(part, &works);
    }
    let (recs, found) = performances(id, &txn, ctx).await?;
    for rec in found {
        for track in &rec.tracks {
            add_tags(&mut related.artists, recs.performers(track.id));
        }
        related.recs.push(RelatedRec {
            id: rec.id,
            name: rec.name,
            path: rec.path,
        });
    }
    Ok(related)
}
