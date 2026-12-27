//! Libraries, as a whole. Anyone who may read sees them all, and admins manage them.
//!
//! A library is a file, which `Libraries` looks after. Everything about it is inside, except its id.

use super::{config, nullable, valid_name};
use crate::app::App;
use crate::config::FavoriteLibrary;
use crate::context::{Ctx, Permission};
use crate::error::{Error, Result};
use crate::libraries::LibraryProblem;
use crate::media_file;
use crate::model::{Library, LibraryId, ServerLibrary};
use crate::page::{PageRef, Paged};
use crate::repo;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;
use utoipa::ToSchema;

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
    /// The folder with its music, inside the server's media root. Empty for the root itself. Null if we
    /// don't know, and an admin has to set it: nothing plays until then.
    #[schema(required)]
    pub media_root_subpath: Option<String>,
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
    /// The folder with its music, inside the server's media root. Empty for the root itself, and null
    /// for none.
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<String>)]
    pub media_root_subpath: Option<Option<String>>,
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
    if let Some(folder) = input.media_root_subpath {
        let folder = match folder {
            Some(folder) => Some(valid_folder(folder, ctx).await?),
            None => None,
        };
        set_folder(id, folder, ctx).await?;
    }
    info(id, ctx).await
}

async fn set_favorite(id: LibraryId, favorite: bool, ctx: &mut Ctx) -> Result<()> {
    let (txn, ctx) = ctx.write_app().await?;
    if favorite {
        config::save(&FavoriteLibrary(Some(id)), &txn, ctx).await?;
    } else if ctx.app().setting::<FavoriteLibrary>(&txn).await?.0 == Some(id) {
        config::clear::<FavoriteLibrary>(&txn, ctx).await?;
    }
    txn.commit().await
}

async fn valid_folder(folder: String, ctx: &Ctx) -> Result<String> {
    let folder = media_file::clean(&folder).ok_or(Error::Invalid(
        "The music folder has to be a path inside the media root, without a / at the start",
    ))?;
    let root = ctx.app().args.media_root.clone();
    let looking = tokio::task::spawn_blocking(move || {
        media_file::find_folder(&root, &folder).map(|found| found.map(|_| folder))
    });
    let found = looking.await.map_err(anyhow::Error::from)?;
    let found = found.map_err(anyhow::Error::from)?;
    found.ok_or(Error::Invalid("There's no such folder in the media root"))
}

async fn set_folder(id: LibraryId, folder: Option<String>, ctx: &mut Ctx) -> Result<()> {
    let (txn, ctx) = ctx.write_app().await?;
    let library = ServerLibrary {
        id,
        media_root_subpath: folder,
    };
    repo::server_library::save(&library, &txn, ctx).await?;
    txn.commit().await
}

/// How many tracks to look for, to tell whether a library's music is in a folder.
const SAMPLE: u32 = 100;

/// Weird: the server does this as it starts. Looks for the music of each library of which we don't know
/// where it is, such as one that has just turned up: in the media root, and then in each folder there. If
/// it's in none, or in several, an admin has to say.
pub async fn find_music(app: &App) -> Result<()> {
    let mut looked = Vec::new();
    for id in app.libraries.ids() {
        let txn = app.weird_read_app().await?;
        let known = repo::server_library::get(id, &txn).await?;
        if known.is_some_and(|known| known.media_root_subpath.is_some()) {
            continue;
        }
        let media_root_subpath = look_for_music(id, app).await.unwrap_or_else(|error| {
            tracing::warn!(%id, "couldn't look for a library's music: {error:#}");
            None
        });
        looked.push(ServerLibrary {
            id,
            media_root_subpath,
        });
    }
    if looked.is_empty() {
        return Ok(());
    }
    let txn = app.weird_write_app().await?;
    for library in looked {
        repo::server_library::add(library, &txn).await?;
    }
    txn.commit().await
}

async fn look_for_music(id: LibraryId, app: &App) -> Result<Option<String>> {
    let txn = app.weird_read_library(id).await?;
    let paths = repo::asset::first_paths(SAMPLE, &txn).await?;
    let root = app.args.media_root.clone();
    let looking = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        if has_most(&root, "", &paths) {
            return Ok(Some(String::new()));
        }
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&root)? {
            let name = entry?.file_name();
            // Hidden ones, and a NAS's own, such as its trash
            let name = name
                .to_str()
                .filter(|name| !name.starts_with(['.', '#', '@']));
            let folder = name.and_then(media_file::clean);
            found.extend(folder.filter(|folder| has_most(&root, folder, &paths)));
        }
        Ok(found.pop().filter(|_| found.is_empty()))
    });
    let found = looking.await.map_err(anyhow::Error::from)?;
    Ok(found.map_err(anyhow::Error::from)?)
}

/// Whether more than half of the files are there.
fn has_most(root: &Path, folder: &str, paths: &[String]) -> bool {
    let is_missing = |path: &&String| {
        let path = media_file::join(folder, path);
        !matches!(media_file::find(root, &path), Ok(Some(_)))
    };
    // Enough to tell, since a missing one takes the longest
    let enough = paths.len().div_ceil(2);
    paths.iter().filter(is_missing).take(enough).count() < enough
}

/// Moves a library's file to the trash, from where only someone with access to the server's files
/// can get it back.
pub async fn delete(id: LibraryId, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().libraries.delete(id).await?;
    let (txn, ctx) = ctx.write_app().await?;
    repo::server_library::delete(id, &txn, ctx).await?;
    txn.commit().await
}

/// Looks at the files again, after someone has changed them by hand.
pub async fn refresh(ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    ctx.app().libraries.refresh().await?;
    find_music(ctx.app()).await
}

async fn publish(
    copy_of: Option<LibraryId>,
    library: Library,
    id: LibraryId,
    ctx: &mut Ctx,
) -> Result<LibraryInfo> {
    let mut draft = ctx.app().libraries.draft(copy_of).await?;
    let txn = draft.write().await?;
    repo::library::save(library, &txn, ctx).await?;
    txn.commit().await?;
    draft.publish(id).await?;
    tracing::info!(%id, copy_of = copy_of.map(tracing::field::display), "made a library");
    // A copy's tracks have the same paths, so its music is in the same place
    let folder = info(copy_of.unwrap_or(id), ctx).await?.media_root_subpath;
    set_folder(id, folder, ctx).await?;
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
    let known = repo::server_library::get(id, &txn).await?;
    Ok(LibraryInfo {
        media_root_subpath: known.and_then(|known| known.media_root_subpath),
        id,
        favorite: ctx.app().setting::<FavoriteLibrary>(&txn).await?.0 == Some(id),
        library,
        problem,
    })
}
