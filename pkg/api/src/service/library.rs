//! Libraries, as a whole. Anyone who may read sees them all, and admins manage them.
//!
//! A library is a file, which `Libraries` looks after. Everything about it is inside, except its id.

use super::valid_name;
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::libraries::LibraryProblem;
use crate::model::{Library, LibraryId, Setting};
use crate::page::{PageRef, Paged};
use crate::repo;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The setting with the id of the favorite. That library may be gone.
const FAVORITE: &str = "library.favorite";

#[derive(Debug, Serialize, ToSchema)]
pub struct LibraryInfo {
    pub id: LibraryId,
    /// What the library says about itself, or null if it can't be read.
    #[schema(required)]
    pub library: Option<Library>,
    /// Why it can't be read, or null if it can.
    #[schema(required)]
    pub problem: Option<LibraryProblem>,
    /// The one that the web app opens first, for everyone. There's one at most.
    pub favorite: bool,
}

impl LibraryInfo {
    fn matches(&self, q: &str) -> bool {
        let name = self.library.as_ref().map_or("", |library| &library.name);
        name.to_lowercase().contains(&q.trim().to_lowercase())
    }
}

/// Libraries with this in their name. One that can't be read has no name, so only an empty search
/// finds it.
pub async fn search(q: String, page: PageRef, ctx: &Ctx) -> Result<Paged<LibraryInfo>> {
    ctx.require_permission(&[Permission::Read]).await?;
    let mut found = Vec::new();
    for id in ctx.app().libraries.ids() {
        match info(id, ctx).await {
            Ok(info) if info.matches(&q) => found.push(info),
            Ok(_) | Err(Error::NotFound(_)) => {} // Or deleted since
            Err(error) => return Err(error),
        }
    }
    page.of(found, |info| info.id)
}

pub async fn get(id: LibraryId, ctx: &Ctx) -> Result<LibraryInfo> {
    ctx.require_permission(&[Permission::Read]).await?;
    info(id, ctx).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLibrary {
    pub name: String,
}

/// Creates an empty library.
pub async fn create(input: CreateLibrary, ctx: &mut Ctx) -> Result<LibraryInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let library = Library {
        name: valid_name(&input.name)?,
        created_at: Utc::now(),
        forked_from: None,
    };
    publish(None, library, LibraryId::new(), ctx).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ForkLibrary {
    /// The name of the new library.
    pub name: String,
}

/// Creates a library that starts as a copy of another. What's in it keeps its ids.
pub async fn fork(id: LibraryId, input: ForkLibrary, ctx: &mut Ctx) -> Result<LibraryInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let library = Library {
        name: valid_name(&input.name)?,
        created_at: Utc::now(),
        forked_from: Some(id),
    };
    publish(Some(id), library, LibraryId::new(), ctx).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplaceLibrary {
    /// The library to copy, which stays as it is.
    pub source: LibraryId,
}

/// Replaces everything in a library with a copy of what's in another. It keeps its id and its name,
/// and what it was goes to the trash. This is also how to repair one that's damaged.
pub async fn replace_with(
    id: LibraryId,
    input: ReplaceLibrary,
    ctx: &mut Ctx,
) -> Result<LibraryInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    if input.source == id {
        return Err(Error::Invalid("A library can't replace itself"));
    }
    let library = match info(id, ctx).await?.library {
        Some(library) => library,
        // It can't say what its name was
        None => find(input.source, ctx).await?,
    };
    publish(Some(input.source), library, id, ctx).await
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateLibrary {
    pub name: Option<String>,
    /// True makes this the favorite, instead of any other.
    pub favorite: Option<bool>,
}

pub async fn update(id: LibraryId, input: UpdateLibrary, ctx: &mut Ctx) -> Result<LibraryInfo> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let mut library = find(id, ctx).await?;
    if let Some(name) = &input.name {
        library.name = valid_name(name)?;
        let (txn, ctx) = ctx.write_library(id).await?;
        repo::library::save(library, &txn, ctx).await?;
        txn.commit().await?;
    }
    if let Some(favorite) = input.favorite {
        set_favorite(id, favorite, ctx).await?;
    }
    info(id, ctx).await
}

async fn set_favorite(id: LibraryId, favorite: bool, ctx: &mut Ctx) -> Result<()> {
    let (txn, ctx) = ctx.write_app().await?;
    if favorite {
        let setting = Setting {
            id: FAVORITE.into(),
            value: id.to_string().into(),
        };
        repo::config::save(&setting, &txn, ctx).await?;
    } else if ctx.app().setting(FAVORITE, &txn).await? == Some(id) {
        repo::config::delete(FAVORITE, &txn, ctx).await?;
    }
    txn.commit().await
}

/// Moves a library's file to the trash, from where only someone with access to the server's files
/// can get it back.
pub async fn delete(id: LibraryId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().libraries.delete(id).await
}

/// Looks at the files again, after someone has changed them by hand.
pub async fn refresh(ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().libraries.refresh().await
}

async fn publish(
    copy_of: Option<LibraryId>,
    library: Library,
    id: LibraryId,
    ctx: &Ctx,
) -> Result<LibraryInfo> {
    let mut draft = ctx.app().libraries.draft(copy_of).await?;
    let txn = draft.write().await?;
    repo::library::save(library, &txn, ctx).await?;
    txn.commit().await?;
    draft.publish(id).await?;
    info(id, ctx).await
}

async fn find(id: LibraryId, ctx: &Ctx) -> Result<Library> {
    let txn = ctx.read_library(id).await?;
    let library = repo::library::get(&txn, ctx).await?;
    library.ok_or(Error::BadLibrary(LibraryProblem::Damaged))
}

/// Works for a library with a problem, so that it doesn't get in the way of the others.
async fn info(id: LibraryId, ctx: &Ctx) -> Result<LibraryInfo> {
    let (library, problem) = match find(id, ctx).await {
        Ok(library) => (Some(library), None),
        Err(Error::BadLibrary(problem)) => (None, Some(problem)),
        Err(Error::Internal(error)) => {
            tracing::error!(%id, "failed to read a library: {error:#}");
            (None, Some(LibraryProblem::Damaged))
        }
        Err(error) => return Err(error),
    };
    let txn = ctx.read_app().await?;
    Ok(LibraryInfo {
        id,
        favorite: ctx.app().setting(FAVORITE, &txn).await? == Some(id),
        library,
        problem,
    })
}
