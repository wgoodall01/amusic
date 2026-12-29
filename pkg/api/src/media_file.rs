//! Finding a music file on the disk.
//!
//! `Dvořák` can be spelled with one character for the `ř`, which is NFC, or with an `r` and an accent,
//! which is NFD. People can't tell them apart, but they're different bytes. A library has paths in NFC,
//! and storage does as it pleases: it may keep what it's given, convert it, or take both as the same.

use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// What we play: the end of the file's name, and its type.
const FORMATS: &[(&str, &str)] = &[
    ("aac", "audio/aac"),
    ("aif", "audio/aiff"),
    ("aiff", "audio/aiff"),
    ("flac", "audio/flac"),
    ("m4a", "audio/mp4"),
    ("mp3", "audio/mpeg"),
    ("mp4", "audio/mp4"),
    ("oga", "audio/ogg"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("wav", "audio/wav"),
];

/// The format of a file: its extension in lower case, and its type. None if it isn't music.
pub fn format(path: &str) -> Option<(&'static str, &'static str)> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    FORMATS
        .iter()
        .copied()
        .find(|(known, _)| *known == extension)
}

/// Finds a file by its path in a folder, however the disk spells it. None if it isn't there, or if it's
/// really somewhere outside the folder. Reads the disk, so don't call it from async code.
pub fn find(root: &Path, path: &str) -> io::Result<Option<PathBuf>> {
    find_if(root, path, Metadata::is_file)
}

/// The same for a folder. An empty path is `root` itself.
pub fn find_folder(root: &Path, path: &str) -> io::Result<Option<PathBuf>> {
    find_if(root, path, Metadata::is_dir)
}

/// A path as we save it: without extra slashes, and in NFC. None if it doesn't stay inside.
pub fn clean(path: &str) -> Option<String> {
    Some(names(path)?.join("/").nfc().collect())
}

/// Either can be empty.
pub fn join(folder: &str, path: &str) -> String {
    let parts = [folder, path];
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("/")
}

/// None if it doesn't stay inside.
fn names(path: &str) -> Option<Vec<&str>> {
    let name = |part| match part {
        Component::Normal(name) => name.to_str(),
        _ => None,
    };
    Path::new(path).components().map(name).collect()
}

type Kind = fn(&Metadata) -> bool;

fn find_if(root: &Path, path: &str, kind: Kind) -> io::Result<Option<PathBuf>> {
    let Some(names) = names(path) else {
        return Ok(None);
    };
    let found = if is(&root.join(path), kind)? {
        Some(root.join(path))
    } else {
        respelled(root, &names, kind)?
    };
    // A link can lead anywhere
    let real_root = unless_missing(fs::canonicalize(root))?;
    Ok(match (found, real_root) {
        (Some(found), Some(root)) if fs::canonicalize(&found)?.starts_with(&root) => Some(found),
        _ => None,
    })
}

/// Looks through the folders, one name at a time, since a path can mix spellings. A folder can be there
/// twice, spelled both ways, so this tries each.
fn respelled(folder: &Path, names: &[&str], kind: Kind) -> io::Result<Option<PathBuf>> {
    let Some((name, rest)) = names.split_first() else {
        return Ok(is(folder, kind)?.then(|| folder.to_path_buf()));
    };
    let Some(entries) = unless_missing(fs::read_dir(folder))? else {
        return Ok(None);
    };
    for entry in entries {
        let found = entry?.file_name();
        if found
            .to_str()
            .is_some_and(|found| found.nfc().eq(name.nfc()))
            && let Some(path) = respelled(&folder.join(found), rest, kind)?
        {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn is(path: &Path, kind: Kind) -> io::Result<bool> {
    Ok(unless_missing(fs::metadata(path))?.is_some_and(|found| kind(&found)))
}

fn unless_missing<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(found) => Ok(Some(found)),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NFC: &str = "Dvo\u{159}\u{e1}k";
    const NFD: &str = "Dvor\u{30c}a\u{301}k";

    #[test]
    fn a_file_is_found_however_it_is_spelled() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join(NFD).join("Op. 95")).unwrap();
        let file = root.join(NFD).join("Op. 95").join(format!("{NFC}.m4a"));
        fs::write(&file, "x").unwrap();
        let path = format!("{NFC}/Op. 95/{NFC}.m4a");
        assert!(find(root, &path).unwrap().is_some());
        // macOS finds it either way, so make sure that we do too
        let names: Vec<_> = path.split('/').collect();
        let found = respelled(root, &names, Metadata::is_file).unwrap().unwrap();
        assert_eq!(fs::read(&found).unwrap(), b"x");
        assert!(found.to_str().unwrap().contains(NFD));

        for missing in ["Dvorak/Op. 95/x.m4a", "Dvo\u{159}\u{e1}k", "", "nope.m4a"] {
            assert_eq!(find(root, missing).unwrap(), None, "{missing}");
        }
        // A file where there should be a folder
        assert_eq!(find(root, &format!("{path}/x")).unwrap(), None);
    }

    #[test]
    fn a_path_stays_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        fs::create_dir(&root).unwrap();
        let outside = dir.path().join("secret.m4a");
        fs::write(&outside, "x").unwrap();
        for path in [
            "../secret.m4a",
            "a/../../secret.m4a",
            outside.to_str().unwrap(),
        ] {
            assert_eq!(find(&root, path).unwrap(), None, "{path}");
            assert_eq!(clean(path), None, "{path}");
        }
        std::os::unix::fs::symlink(&outside, root.join("link.m4a")).unwrap();
        assert_eq!(find(&root, "link.m4a").unwrap(), None);
        std::os::unix::fs::symlink(dir.path(), root.join("up")).unwrap();
        assert_eq!(find_folder(&root, "up").unwrap(), None);
        fs::write(root.join("a.m4a"), "x").unwrap();
        std::os::unix::fs::symlink("a.m4a", root.join("b.m4a")).unwrap();
        assert!(find(&root, "b.m4a").unwrap().is_some());
    }

    #[test]
    fn folders_have_one_spelling() {
        assert_eq!(clean("").as_deref(), Some(""));
        assert_eq!(clean(&format!("a//{NFD}/")), Some(format!("a/{NFC}")));
        assert_eq!(join("", "b"), "b");
        assert_eq!(join("a", "b/c"), "a/b/c");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join(NFD)).unwrap();
        assert!(find_folder(root, NFC).unwrap().is_some());
        assert_eq!(find_folder(root, "").unwrap().as_deref(), Some(root));
        assert_eq!(find_folder(root, "nope").unwrap(), None);
        assert_eq!(find(root, NFC).unwrap(), None);
    }

    #[test]
    fn only_music_has_a_format() {
        assert_eq!(format("a/B.M4A"), Some(("m4a", "audio/mp4")));
        for path in ["a.txt", "a", "a.m4p", ".m4a", ""] {
            assert_eq!(format(path), None, "{path}");
        }
    }
}
