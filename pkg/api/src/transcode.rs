//! Making music files in other formats, with ffmpeg, and keeping the results for a while.
//!
//! A file is always made whole, whoever asked and whether or not they wait for it. Meanwhile, whoever
//! wants it from the beginning gets what there is so far. Everybody else waits until it's done.

use crate::error::{Error, Result};
use crate::log::note;
use anyhow::{Context, anyhow, bail};
use futures_util::stream::{self, Stream};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Semaphore, watch};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

/// How many files are made at once. Each takes a whole processor.
const AT_ONCE: usize = 2;
/// How often to look for more of a file that's being made.
const LOOK: Duration = Duration::from_millis(50);
/// Added to the name of a file that isn't whole.
const PART: &str = "part";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Loses nothing.
    Flac,
    /// Opus at 128 kbit/s, in an Ogg file.
    Opus,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Opus => "opus",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Flac => "audio/flac",
            Self::Opus => "audio/ogg",
        }
    }

    fn args(self, lossy: bool) -> &'static [&'static str] {
        match self {
            // Decoded, a lossy file has no sample size, and ffmpeg would take 24 bits, which are mostly noise
            Self::Flac if lossy => &["-c:a", "flac", "-sample_fmt", "s16", "-f", "flac"],
            Self::Flac => &["-c:a", "flac", "-f", "flac"],
            Self::Opus => &["-c:a", "libopus", "-b:a", "128k", "-f", "ogg"],
        }
    }
}

/// What to make another format of.
pub struct Source {
    /// Names the track, and nothing else.
    pub id: String,
    pub path: PathBuf,
    /// Whether it has lost something already.
    pub lossy: bool,
}

pub enum Transcoded {
    /// It's there as long as the `Lease` is.
    Whole(PathBuf, Lease),
    /// Everything from the beginning, as it's made.
    Growing(File, Progress),
}

pub struct Transcoder(Arc<Cache>);

struct Cache {
    folder: PathBuf,
    /// How many bytes to keep, as of the last request.
    size: AtomicU64,
    slots: Semaphore,
    shutdown: CancellationToken,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The files being made.
    making: HashMap<String, Progress>,
    /// How many leases each file has.
    leases: HashMap<String, usize>,
}

struct Stats {
    files: u64,
    bytes: u64,
    max_bytes: u64,
    /// Including those that wait for their turn.
    making: usize,
}

/// None until it's done.
type Progress = watch::Receiver<Option<Result<(), String>>>;

/// Keeps a file from being deleted.
pub struct Lease {
    cache: Arc<Cache>,
    key: String,
}

impl Transcoder {
    /// Forgets what wasn't finished the last time.
    pub fn open(folder: PathBuf, shutdown: CancellationToken) -> anyhow::Result<Self> {
        fs::create_dir_all(&folder)
            .with_context(|| format!("Failed to create {}", folder.display()))?;
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            if is_part(&path) {
                fs::remove_file(path)?;
            }
        }
        Ok(Self(Arc::new(Cache {
            folder,
            size: AtomicU64::new(0),
            slots: Semaphore::new(AT_ONCE),
            shutdown,
            state: Mutex::default(),
        })))
    }

    /// Makes the file, unless it's there. `growing` says that the caller can take it while it's being
    /// made. Afterwards, at most `size` bytes are kept.
    pub async fn get(
        &self,
        source: Source,
        format: Format,
        growing: bool,
        size: u64,
    ) -> Result<Transcoded> {
        let cache = &self.0;
        cache.size.store(size, Ordering::Relaxed);
        let args = format.args(source.lossy);
        let key = key(&source, args)?;
        let lease = cache.lease(&key);
        let (path, part) = (cache.folder.join(&key), cache.part(&key));
        let mut progress = {
            let mut state = cache.lock();
            if let Ok(file) = File::options().append(true).open(&path) {
                // The oldest go first
                file.set_modified(SystemTime::now())?;
                note("transcode_cache", "hit");
                return Ok(Transcoded::Whole(path, lease));
            }
            let progress = match state.making.get(&key) {
                Some(progress) => {
                    // Somebody else asked just before
                    note("transcode_cache", "in_progress");
                    progress.clone()
                }
                None => {
                    note("transcode_cache", "miss");
                    File::create(&part)?;
                    let (sender, progress) = watch::channel(None);
                    state.making.insert(key.clone(), progress.clone());
                    let making = cache
                        .clone()
                        .make(key.clone(), source.path, format, args, sender);
                    tokio::spawn(making.in_current_span());
                    progress
                }
            };
            if growing {
                return Ok(Transcoded::Growing(File::open(part)?, progress));
            }
            progress
        };
        let began = Instant::now();
        let done = progress.wait_for(Option::is_some).await;
        note("transcode_waited_ms", ms(began.elapsed()));
        let done = done.ok().and_then(|done| done.clone());
        match done {
            Some(Ok(())) => Ok(Transcoded::Whole(path, lease)),
            _ if cache.shutdown.is_cancelled() => Err(Error::Stopping),
            Some(Err(error)) => Err(anyhow!(error).into()),
            None => Err(anyhow!("it stopped by itself").into()),
        }
    }
}

/// Reads a file while it's being made.
pub fn follow(file: File, progress: Progress) -> impl Stream<Item = std::io::Result<Vec<u8>>> {
    let file = tokio::fs::File::from_std(file);
    stream::unfold(Some((file, progress)), |state| async move {
        let (mut file, mut progress) = state?;
        loop {
            // Before reading, or the end could come in between
            let done = progress.borrow().clone();
            let gone = progress.has_changed().is_err();
            let mut bytes = vec![0; 64 * 1024];
            match file.read(&mut bytes).await {
                Ok(0) => {}
                Ok(read) => {
                    bytes.truncate(read);
                    return Some((Ok(bytes), Some((file, progress))));
                }
                Err(error) => return Some((Err(error), None)),
            }
            match done {
                Some(Ok(())) => return None,
                Some(Err(error)) => return Some((Err(std::io::Error::other(error)), None)),
                None if gone => return Some((Err(std::io::Error::other("it stopped")), None)),
                None => {
                    let _ = tokio::time::timeout(LOOK, progress.changed()).await;
                }
            }
        }
    })
}

/// The same track can have another file later, and the same id in another library.
fn key(source: &Source, args: &[&str]) -> Result<String> {
    let file = fs::metadata(&source.path)?;
    let made_from = (&source.id, &source.path, file.modified()?, file.len(), args);
    let hash = blake3::hash(format!("{made_from:?}").as_bytes());
    Ok(hash.to_hex().to_string())
}

fn ms(duration: Duration) -> u64 {
    duration.as_millis() as u64
}

fn is_part(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == PART)
}

impl Cache {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn part(&self, key: &str) -> PathBuf {
        self.folder.join(key).with_extension(PART)
    }

    fn lease(self: &Arc<Self>, key: &str) -> Lease {
        *self.lock().leases.entry(key.into()).or_default() += 1;
        Lease {
            cache: self.clone(),
            key: key.into(),
        }
    }

    async fn make(
        self: Arc<Self>,
        key: String,
        source: PathBuf,
        format: Format,
        args: &'static [&'static str],
        done: watch::Sender<Option<Result<(), String>>>,
    ) {
        let _lease = self.lease(&key);
        let part = self.part(&key);
        let source_bytes = fs::metadata(&source).map_or(0, |file| file.len());
        let state = self.stats();
        tracing::info!(
            key,
            format = format.name(),
            source = %source.display(),
            source_bytes,
            transcodes = state.making,
            cache_files = state.files,
            cache_bytes = state.bytes,
            cache_max_bytes = state.max_bytes,
            "started transcoding"
        );
        let began = Instant::now();
        let made = tokio::select! {
            made = self.ffmpeg(&source, args, &part) => made,
            () = self.shutdown.cancelled() => Err(anyhow!("the server is shutting down")),
        };
        let mut state = self.lock();
        let made = match made {
            Ok(took) => fs::rename(&part, self.folder.join(&key))
                .map(|()| took)
                .map_err(Into::into),
            Err(error) => {
                let _ = fs::remove_file(&part);
                Err(error)
            }
        };
        state.making.remove(&key);
        drop(state);
        let made = made.map_err(|error| {
            let took_ms = ms(began.elapsed());
            let source = source.display();
            if self.shutdown.is_cancelled() {
                tracing::info!(key, %source, took_ms, "stopped transcoding, since the server is stopping");
            } else {
                let error = format!("{error:#}");
                tracing::error!(key, %source, took_ms, error, "failed to transcode");
            }
            format!("Failed to transcode {source}: {error:#}")
        });
        let made = made.map(|took| {
            let state = self.stats();
            tracing::info!(
                key,
                format = format.name(),
                source_bytes,
                bytes = fs::metadata(self.folder.join(&key)).map_or(0, |file| file.len()),
                // For a turn, since only so many run at once
                waited_ms = ms(began.elapsed().saturating_sub(took)),
                took_ms = ms(took),
                transcodes = state.making,
                cache_files = state.files,
                cache_bytes = state.bytes,
                cache_max_bytes = state.max_bytes,
                "transcoded"
            );
        });
        done.send_replace(Some(made));
    }

    /// Returns how long it took, once it had its turn.
    async fn ffmpeg(&self, source: &Path, args: &[&str], to: &Path) -> anyhow::Result<Duration> {
        let _slot = self.slots.acquire().await?;
        let began = Instant::now();
        // It writes to a file and not to us, so that at the end it can put the length at the beginning
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-i"])
            .arg(source)
            .args(["-map", "0:a:0", "-map_metadata", "-1"])
            .args(args)
            .arg(to)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .context("ffmpeg didn't start. Is it installed?")?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        if !said.trim().is_empty() {
            // There may be a gap in the music
            let said: String = said.trim().chars().take(2000).collect();
            tracing::warn!(source = %source.display(), said, "ffmpeg found something wrong with a file");
        }
        Ok(began.elapsed())
    }

    /// For the log. Zeros if the folder can't be read.
    fn stats(&self) -> Stats {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let files = files.filter(|file| !is_part(&file.path()));
        let (files, bytes) = files.fold((0, 0), |(files, bytes), file| {
            (
                files + 1,
                bytes + file.metadata().map_or(0, |file| file.len()),
            )
        });
        Stats {
            files,
            bytes,
            max_bytes: self.size.load(Ordering::Relaxed),
            making: self.lock().making.len(),
        }
    }

    /// Deletes what was last used longest ago, until the rest fits.
    fn trim(&self, state: &State) -> std::io::Result<()> {
        let size = self.size.load(Ordering::Relaxed);
        let mut total = 0;
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let (path, file) = (entry.path(), entry.metadata()?);
            let name = entry.file_name();
            let used = name
                .to_str()
                .is_some_and(|key| state.leases.contains_key(key));
            if is_part(&path) {
                continue;
            }
            total += file.len();
            files.push((file.modified()?, file.len(), used, path));
        }
        files.sort();
        // Even if it's too big by itself, the last one stays: skipping around in it would convert it
        // each time. Unless there's no cache at all
        if size > 0 {
            files.pop();
        }
        let (mut deleted, before) = (0, total);
        for (_, len, used, path) in files {
            if total <= size {
                break;
            }
            if !used {
                fs::remove_file(path)?;
                total -= len;
                deleted += 1;
            }
        }
        if deleted > 0 {
            tracing::info!(
                deleted,
                deleted_bytes = before - total,
                cache_bytes = total,
                cache_max_bytes = size,
                "deleted what was used longest ago from the transcode cache"
            );
        }
        Ok(())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = self.cache.lock();
        if let Some(leases) = state.leases.get_mut(&self.key) {
            *leases -= 1;
            if *leases == 0 {
                state.leases.remove(&self.key);
            }
        }
        if let Err(error) = self.cache.trim(&state) {
            tracing::error!(%error, "failed to delete old transcoded files");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::TryStreamExt;
    use tempfile::TempDir;

    /// So many seconds of noise, in 16-bit stereo.
    fn wav(seconds: u32) -> Vec<u8> {
        let size = seconds * 44_100 * 4;
        let mut file = Vec::new();
        file.extend(b"RIFF");
        file.extend((size + 36).to_le_bytes());
        file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        file.extend(44_100_u32.to_le_bytes());
        file.extend((44_100_u32 * 4).to_le_bytes());
        file.extend(b"\x04\0\x10\0data");
        file.extend(size.to_le_bytes());
        let mut noise = 1_u32;
        file.extend((0..size).map(|_| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 24) as u8
        }));
        file
    }

    struct Test {
        dir: TempDir,
        transcoder: Transcoder,
        shutdown: CancellationToken,
    }

    const KEEP: u64 = 1 << 30;

    impl Test {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for (name, seconds) in [("a", 5), ("b", 5), ("c", 5), ("long", 60)] {
                fs::write(dir.path().join(name), wav(seconds)).unwrap();
            }
            fs::write(dir.path().join("bad"), "not music").unwrap();
            let shutdown = CancellationToken::new();
            let transcoder = Transcoder::open(dir.path().join("cache"), shutdown.clone()).unwrap();
            Self {
                dir,
                transcoder,
                shutdown,
            }
        }

        async fn get(&self, name: &str, growing: bool, size: u64) -> Result<Transcoded> {
            let source = Source {
                id: name.into(),
                path: self.dir.path().join(name),
                lossy: false,
            };
            self.transcoder
                .get(source, Format::Flac, growing, size)
                .await
        }

        /// All of it, once it's whole.
        async fn whole(&self, name: &str, size: u64) -> Vec<u8> {
            match self.get(name, false, size).await.unwrap() {
                Transcoded::Whole(path, _lease) => fs::read(path).unwrap(),
                Transcoded::Growing(..) => panic!("it isn't whole"),
            }
        }

        async fn growing(&self, name: &str) -> std::io::Result<Vec<u8>> {
            match self.get(name, true, KEEP).await.unwrap() {
                Transcoded::Growing(file, progress) => {
                    let parts: Vec<_> = follow(file, progress).try_collect().await?;
                    Ok(parts.concat())
                }
                Transcoded::Whole(..) => panic!("it was there"),
            }
        }

        fn cached(&self) -> usize {
            // The one who made it may not have let go of it yet
            for _ in 0..100 {
                if self.transcoder.0.lock().leases.is_empty() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            fs::read_dir(self.dir.path().join("cache")).unwrap().count()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn everybody_gets_what_one_made() {
        let test = Test::new();
        let (first, second, waited, other) = tokio::join!(
            test.growing("long"),
            test.growing("long"),
            test.whole("long", KEEP),
            test.whole("a", KEEP),
        );
        let (first, second) = (first.unwrap(), second.unwrap());
        assert!(waited.starts_with(b"fLaC") && waited.len() > other.len());
        // The length and such are in the beginning, and only known at the end
        assert!(first.len() == waited.len() && first == second);
        assert_eq!(first[42..], waited[42..]);
        assert_eq!(test.cached(), 2);
        assert!(matches!(
            test.get("long", true, KEEP).await,
            Ok(Transcoded::Whole(..))
        ));

        // It isn't the same music any more
        fs::write(test.dir.path().join("a"), wav(6)).unwrap();
        assert!(test.whole("a", KEEP).await.len() > other.len());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_cache_keeps_what_was_used_last() {
        let test = Test::new();
        let size = test.whole("a", KEEP).await.len() as u64;
        let room = size * 5 / 2;
        test.whole("b", room).await;
        test.whole("a", room).await;
        test.whole("c", room).await;
        assert_eq!(test.cached(), 2);
        let has =
            async |name| matches!(test.get(name, true, room).await, Ok(Transcoded::Whole(..)));
        assert!(has("a").await && has("c").await);

        // One that never fits stays until something else is used
        assert!(!test.whole("long", size / 2).await.is_empty());
        assert_eq!(test.cached(), 1);
        assert!(matches!(
            test.get("long", true, size / 2).await,
            Ok(Transcoded::Whole(..))
        ));
        test.whole("a", room).await;
        assert_eq!(test.cached(), 1);

        // Without a cache, it's there for as long as it's used
        let Ok(Transcoded::Whole(path, lease)) = test.get("b", false, 0).await else {
            panic!("it isn't whole");
        };
        assert!(path.exists());
        drop(lease);
        assert_eq!(test.cached(), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_fails_leaves_nothing() {
        let test = Test::new();
        assert!(test.get("bad", false, KEEP).await.is_err());
        assert!(test.growing("bad").await.is_err());
        assert_eq!(test.cached(), 0);

        let (long, ()) = tokio::join!(test.growing("long"), async {
            test.shutdown.cancel();
        });
        assert!(long.is_err());
        assert_eq!(test.cached(), 0);

        let left = test.dir.path().join("cache/x.part");
        fs::write(&left, "x").unwrap();
        Transcoder::open(test.dir.path().join("cache"), CancellationToken::new()).unwrap();
        assert!(!left.exists());
    }
}
