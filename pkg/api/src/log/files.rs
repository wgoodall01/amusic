//! The log on the disk, in `logs` in the app's folder: `amusic.log`, and older ones such as
//! `amusic.log.20261226T201500.123Z.gz`. Each line is a `LogLine`, as JSON.

use anyhow::{Context, Result};
use chrono::Utc;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::value::RawValue;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use std::time::Duration;

const NAME: &str = "amusic.log";
/// How many lines can wait for the disk. Any more are lost, rather than hold up the server. `seq` tells.
const WAITING: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Of one file, in bytes, before it's compressed.
    pub max_file_size: u64,
    /// How many to keep besides `amusic.log`.
    pub max_files: usize,
}

/// Writes in a thread of its own, since a disk can be slow. Dropping it ends that, once everything is
/// written.
pub struct Writer {
    lines: SyncSender<Message>,
    done: Receiver<()>,
}

enum Message {
    Line(Box<RawValue>),
    Limits(Limits),
}

impl Writer {
    pub fn new(dir: PathBuf, limits: Limits) -> io::Result<Self> {
        let (lines, waiting) = sync_channel(WAITING);
        let (finish, done) = sync_channel(1);
        let work = move || {
            let mut files = Files::new(dir, limits);
            // Once, and not for every line, or each would be another line that can't be written
            let mut failed = false;
            let mut check = |result: Result<()>| {
                if let Err(error) = &result
                    && !failed
                {
                    tracing::error!("can't write the log to the disk: {error:#}");
                }
                failed = result.is_err();
            };
            check(files.tidy());
            for message in waiting {
                match message {
                    Message::Line(line) => check(files.write(line.get())),
                    Message::Limits(limits) => {
                        files.limits = limits;
                        check(files.tidy());
                    }
                }
            }
            let _ = finish.send(());
        };
        thread::Builder::new().name("log".into()).spawn(work)?;
        Ok(Self { lines, done })
    }

    pub fn write(&self, line: Box<RawValue>) {
        let _ = self.lines.try_send(Message::Line(line));
    }

    pub fn set_limits(&self, limits: Limits) {
        let _ = self.lines.try_send(Message::Limits(limits));
    }

    /// Waits until everything is written, but not forever.
    pub fn close(self, patience: Duration) {
        drop(self.lines);
        let _ = self.done.recv_timeout(patience);
    }
}

struct Files {
    dir: PathBuf,
    limits: Limits,
    /// `amusic.log`, and how big it is.
    open: Option<(File, u64)>,
}

impl Files {
    fn new(dir: PathBuf, limits: Limits) -> Self {
        Self {
            dir,
            limits,
            open: None,
        }
    }

    fn write(&mut self, line: &str) -> Result<()> {
        let line = format!("{line}\n");
        let size = line.len() as u64;
        let (_, before) = self.file()?;
        if *before > 0 && *before + size > self.limits.max_file_size {
            self.rotate()?;
        }
        let (file, before) = self.file()?;
        let written = file.write_all(line.as_bytes());
        *before += size;
        if written.is_err() {
            // The next line looks again at what's there
            self.open = None;
        }
        written.context("amusic.log")
    }

    fn file(&mut self) -> Result<&mut (File, u64)> {
        // Somebody may have moved it away
        let path = self.dir.join(NAME);
        if self.open.is_none() || !path.exists() {
            fs::create_dir_all(&self.dir).with_context(|| self.dir.display().to_string())?;
            let file = OpenOptions::new().create(true).append(true).open(&path);
            let file = file.with_context(|| path.display().to_string())?;
            let size = file.metadata()?.len();
            self.open = Some((file, size));
        }
        Ok(self.open.as_mut().expect("it was just opened"))
    }

    fn rotate(&mut self) -> Result<()> {
        self.open = None;
        let path = self.dir.join(NAME);
        let old = loop {
            let time = Utc::now().format("%Y%m%dT%H%M%S%.3fZ");
            let old = self.dir.join(format!("{NAME}.{time}"));
            if !old.exists() && !gz(&old).exists() {
                break old;
            }
            thread::sleep(Duration::from_millis(1));
        };
        fs::rename(&path, old).context("can't put amusic.log aside")?;
        self.tidy()
    }

    /// Compresses the old files, also those that a crash left behind, and deletes the oldest.
    fn tidy(&self) -> Result<()> {
        let mut old = Vec::new();
        let files = match fs::read_dir(&self.dir) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error).context(self.dir.display().to_string()),
        };
        for file in files {
            let name = file?.file_name();
            let Some(name) = name.to_str() else { continue };
            let time = name
                .strip_prefix(NAME)
                .and_then(|rest| rest.strip_prefix('.'));
            // Not whatever else somebody keeps here
            if time.is_some_and(|time| time.starts_with(|c: char| c.is_ascii_digit())) {
                old.push(self.dir.join(name));
            }
        }
        // The time in its name puts the newest first
        old.sort_unstable_by(|a, b| b.cmp(a));
        for (n, path) in old.iter().enumerate() {
            if n >= self.limits.max_files {
                fs::remove_file(path)?;
            } else if path.extension().is_none_or(|extension| extension != "gz") {
                compress(path).with_context(|| format!("can't compress {}", path.display()))?;
            }
        }
        Ok(())
    }
}

fn gz(path: &Path) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(".gz");
    path.into()
}

/// The new file only gets its name when it's whole.
fn compress(path: &Path) -> Result<()> {
    let draft = path.with_file_name("compressing.tmp");
    let mut encoder = GzEncoder::new(File::create(&draft)?, Compression::default());
    io::copy(&mut File::open(path)?, &mut encoder)?;
    encoder.finish()?.sync_all()?;
    fs::rename(&draft, gz(path))?;
    Ok(fs::remove_file(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;

    fn names(dir: &Path) -> Vec<String> {
        let files = fs::read_dir(dir).unwrap();
        let mut names: Vec<_> = files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn old_files_are_compressed_and_the_oldest_go() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        let limits = Limits {
            max_file_size: 100,
            max_files: 2,
        };
        let write = |from: usize, to: usize| {
            let mut files = Files::new(logs.clone(), limits.clone());
            for n in from..to {
                files.write(&format!("{{\"n\":\"{n:034}\"}}")).unwrap();
                let size = fs::metadata(logs.join(NAME)).unwrap().len();
                assert!(size <= 100, "{size}");
            }
        };
        // Each line has 43 bytes, so there are two in a file. A restart goes on with the same one
        write(0, 3);
        write(3, 9);
        let found = names(&logs);
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(found[0], NAME);
        let mut all = String::new();
        for name in &found[1..] {
            assert!(name.ends_with("Z.gz"), "{name}");
            let file = File::open(logs.join(name)).unwrap();
            GzDecoder::new(file).read_to_string(&mut all).unwrap();
        }
        all += &fs::read_to_string(logs.join(NAME)).unwrap();
        let numbers = all.lines().map(|line| {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            line["n"].as_str().unwrap().parse::<usize>().unwrap()
        });
        assert_eq!(Vec::from_iter(numbers), [4, 5, 6, 7, 8]);
    }

    #[test]
    fn what_a_crash_left_is_compressed_and_other_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let old = "amusic.log.20260101T000000.000Z";
        for name in [old, "compressing.tmp", "amusic.log.mine", "notes.txt"] {
            fs::write(dir.path().join(name), "x\n").unwrap();
        }
        let limits = Limits {
            max_file_size: 100,
            max_files: 5,
        };
        Files::new(dir.path().into(), limits).tidy().unwrap();
        let expected = [&format!("{old}.gz"), "amusic.log.mine", "notes.txt"];
        assert_eq!(names(dir.path()), expected);
    }
}
