//! The library files, in `library/` in the app's folder. The files there are the libraries: there's
//! no other list, and a file that's gone is a library that's gone.
//!
//! A library's id is the name of its file, such as `lib_01j5kq8x4v3nz9c0h2m6p7r8s0.db`. To change
//! the files, make a `Draft` and publish it, or delete one. Requests that have begun carry on with
//! the file they had, even if it has moved to the trash.

use crate::db::{LibDb, LibSchema, LibWriteTxn, Schema};
use crate::error::{Error, Result};
use crate::model::LibraryId;
use anyhow::Context;
use chrono::Utc;
use derepo::sqlite::rusqlite::{self, Connection, OpenFlags};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio::task::spawn_blocking;
use tracing::Instrument;
use utoipa::ToSchema;

/// The start of `application_id`, which says that a file is a library of ours. The last byte is the
/// version of the format.
const MAGIC: [u8; 3] = *b"amu";
const FORMAT: u8 = 1;

/// Drafts start with this, so they're not libraries yet.
const DRAFT: &str = ".draft-";

/// Why a library can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum LibraryProblem {
    #[error("The file isn't an amusic library")]
    NotALibrary,
    #[error("The library is from a newer version of amusic")]
    Newer,
    #[error("The library is damaged, or can't be read")]
    Damaged,
}

type Opened = Result<Arc<LibDb>, LibraryProblem>;

pub struct Libraries {
    dir: PathBuf,
    opened: RwLock<BTreeMap<LibraryId, Opened>>,
    /// Held while files change, so that it happens one at a time.
    changing: tokio::sync::Mutex<()>,
}

impl Libraries {
    /// Opens every library in a folder, which is created if need be.
    pub async fn open(dir: PathBuf) -> anyhow::Result<Arc<Self>> {
        let context = || format!("Failed to open {}", dir.display());
        std::fs::create_dir_all(&dir).with_context(context)?;
        // Left behind if the server stopped in the middle of something
        for file in std::fs::read_dir(&dir).with_context(context)? {
            let file = file?;
            if file.file_name().to_string_lossy().starts_with(DRAFT) {
                std::fs::remove_file(file.path())?;
            }
        }
        let this = Self {
            dir,
            opened: RwLock::default(),
            changing: Default::default(),
        };
        this.reload().await?;
        Ok(Arc::new(this))
    }

    /// Every library, newest first, including those with a problem.
    pub fn ids(&self) -> Vec<LibraryId> {
        self.opened.read().unwrap().keys().rev().copied().collect()
    }

    pub fn get(&self, id: LibraryId) -> Result<Arc<LibDb>> {
        match self.opened.read().unwrap().get(&id) {
            Some(Ok(db)) => Ok(db.clone()),
            Some(Err(problem)) => Err(Error::BadLibrary(*problem)),
            None => Err(Error::NotFound("library")),
        }
    }

    /// Looks at the folder again, and opens every file again.
    pub async fn refresh(self: &Arc<Self>) -> Result<()> {
        let this = self.clone();
        finish(async move {
            let _changing = this.changing.lock().await;
            this.reload().await
        })
        .await
    }

    /// Begins a new library: an empty one, or a copy of another.
    pub async fn draft(self: &Arc<Self>, copy_of: Option<LibraryId>) -> Result<Draft> {
        // Fails if it doesn't exist, or can't be read
        let copy_of = copy_of.map(|id| self.get(id).map(|_| self.path(id)));
        let copy_of = copy_of.transpose()?;
        let path = self.dir.join(format!("{DRAFT}{}.db", LibraryId::new()));
        let file = DraftFile(path.clone());
        if let Some(original) = copy_of {
            let copy = path.clone();
            spawn_blocking(move || {
                // A plain copy of the file could miss changes that are still in its -wal file
                let copy = copy.to_string_lossy();
                open_to_read(&original)?.execute("VACUUM INTO ?", [copy])
            })
            .await
            .context("Failed to copy a library")??;
        }
        Ok(Draft {
            libraries: self.clone(),
            db: LibDb::open(path).await?,
            file,
        })
    }

    /// Moves a library's file to the trash.
    pub async fn delete(self: &Arc<Self>, id: LibraryId) -> Result<()> {
        let this = self.clone();
        finish(async move {
            let _changing = this.changing.lock().await;
            if !this.trash(id).await? {
                return Err(Error::NotFound("library"));
            }
            this.reload().await
        })
        .await
    }

    fn path(&self, id: LibraryId) -> PathBuf {
        self.dir.join(format!("{id}.db"))
    }

    /// False if there's no such library.
    async fn trash(&self, id: LibraryId) -> Result<bool> {
        // From here on nobody else can get it
        let Some(opened) = self.opened.write().unwrap().remove(&id) else {
            return Ok(false);
        };
        if let Ok(db) = opened
            && let Err(error) = db.checkpoint().await
        {
            tracing::warn!(%id, %error, "failed to checkpoint a library before moving it");
        }
        let path = self.path(id);
        // A folder for each, so that a file keeps its name, and can simply be moved back
        let now = Utc::now().format("%Y-%m-%dT%H-%M-%S%.6fZ").to_string();
        let trash = self.dir.join(".trash").join(now);
        std::fs::create_dir_all(&trash)?;
        // The library itself goes last: without it the others mean nothing, but beside a new
        // library of the same name, SQLite would take them for its own
        for file in with_companions(&path).into_iter().rev() {
            let name = file.file_name().expect("a path to a file");
            ignore_missing(std::fs::rename(&file, trash.join(name)))?;
        }
        tracing::info!(%id, trash = %trash.display(), "moved a library to the trash");
        Ok(true)
    }

    async fn reload(&self) -> Result<()> {
        let mut opened = BTreeMap::new();
        for file in std::fs::read_dir(&self.dir)? {
            let path = file?.path();
            if let Some(id) = id_of(&path) {
                opened.insert(id, open(path).await);
            }
        }
        *self.opened.write().unwrap() = opened;
        Ok(())
    }
}

/// A library file that nobody can see yet. Unless it's published, it goes away when it's dropped.
pub struct Draft {
    libraries: Arc<Libraries>,
    db: LibDb, // Before the file, so that it closes first
    file: DraftFile,
}

impl Draft {
    pub async fn write(&mut self) -> Result<LibWriteTxn<'_>> {
        self.db.write().await
    }

    /// Makes it the library with this id. If there's one already, that goes to the trash.
    pub async fn publish(self, id: LibraryId) -> Result<()> {
        finish(async move {
            let Self {
                libraries,
                db,
                file,
            } = self;
            db.close().await?;
            let _changing = libraries.changing.lock().await;
            libraries.trash(id).await?;
            std::fs::rename(&file.0, libraries.path(id))?;
            libraries.reload().await
        })
        .await
    }
}

struct DraftFile(PathBuf);

impl Drop for DraftFile {
    fn drop(&mut self) {
        for file in with_companions(&self.0) {
            if let Err(error) = ignore_missing(std::fs::remove_file(&file)) {
                tracing::warn!(file = %file.display(), %error, "failed to delete a draft");
            }
        }
    }
}

/// Runs something to its end, even if whoever asked for it goes away in the middle.
async fn finish(change: impl Future<Output = Result<()>> + Send + 'static) -> Result<()> {
    let done = tokio::spawn(change.in_current_span()).await;
    done.context("Failed to change the libraries")?
}

/// None if the file isn't named after a library: the name has to be exactly an id, in lower case.
fn id_of(path: &Path) -> Option<LibraryId> {
    let name = path.file_name()?.to_str()?;
    let id: LibraryId = name.strip_suffix(".db")?.parse().ok()?;
    (name == format!("{id}.db")).then_some(id)
}

async fn open(path: PathBuf) -> Opened {
    let (result, path) = spawn_blocking(|| (check(&path), path))
        .await
        .expect("check doesn't panic");
    let result = match result {
        Ok(Ok(())) => LibDb::open(path.clone()).await,
        Ok(Err(problem)) => {
            tracing::warn!(path = %path.display(), "{problem}");
            return Err(problem);
        }
        Err(error) => Err(error.into()),
    };
    result.map(Arc::new).map_err(|error| {
        tracing::error!(path = %path.display(), "failed to open a library: {error:#}");
        LibraryProblem::Damaged
    })
}

/// Whether a file is a library that we can use. It doesn't change the file, which may be anything.
fn check(path: &Path) -> rusqlite::Result<Result<(), LibraryProblem>> {
    let conn = open_to_read(path)?;
    let pragma = |name| conn.pragma_query_value(None, name, |row| row.get::<_, i32>(0));
    let [magic @ .., format] = pragma("application_id")?.to_be_bytes();
    Ok(if magic != MAGIC {
        Err(LibraryProblem::NotALibrary)
    } else if format > FORMAT || pragma("user_version")? > LibSchema::MIGRATIONS.len() as i32 {
        Err(LibraryProblem::Newer)
    } else {
        Ok(())
    })
}

fn open_to_read(path: &Path) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(path, flags)
}

/// A database, and the files that SQLite keeps beside it.
fn with_companions(path: &Path) -> [PathBuf; 3] {
    ["", "-shm", "-wal"].map(|suffix| {
        let mut path = path.as_os_str().to_owned();
        path.push(suffix);
        path.into()
    })
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
