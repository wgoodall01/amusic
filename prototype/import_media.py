# /// script
# requires-python = ">=3.10"
# dependencies = ["blake3"]
# ///
"""Fill in what the library knows of its files: hashes, fingerprint, ids, length and ffprobe's report.

    uv run prototype/import_media.py [--library FILE] [--media FOLDER] [--again]

It looks at files it hasn't yet, and those that changed since: that is what mtime is for.
"""
import argparse, json, os, sqlite3, sys, unicodedata
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

from inspect_media import inspect

HERE = Path(__file__).parent


def find(root, path):
    """The file at a path in NFC, however the disk spells it: see Files in the README. None if it isn't there."""
    if (root / path).exists():
        return root / path
    at = root
    for name in path.split("/"):
        if not (at / name).exists():
            same = [n for n in (os.listdir(at) if at.is_dir() else ()) if unicodedata.normalize("NFC", n) == name]
            if not same:
                return None
            name = same[0]
        at = at / name
    return at


def look(id, file):
    try:
        return id, inspect(str(file), hash=True, fingerprint=True), None
    except (Exception, SystemExit) as e:  # one bad file shouldn't stop the rest
        return id, None, str(e)


def main(library, media, again=False):
    db = sqlite3.connect(library)
    db.execute("PRAGMA foreign_keys = ON")
    todo, missing = {}, []
    for id, path, mtime, seen in db.execute("""SELECT id, path, mtime, blake3 IS NOT NULL AND EXISTS (SELECT 1 FROM asset_probe WHERE asset_id = asset.id)
            FROM asset ORDER BY path""").fetchall():
        if not (file := find(media, path)):
            missing.append(path)
        elif again or not seen or file.stat().st_mtime_ns != mtime:
            todo[id] = file
    failed = []
    with ProcessPoolExecutor() as pool:
        for done in as_completed([pool.submit(look, id, file) for id, file in todo.items()]):
            id, found, error = done.result()
            if error:
                failed.append(f"{todo[id]}: {error}")
                continue
            blob = lambda k: bytes.fromhex(found[k]) if found[k] else None
            with db:
                db.execute("""UPDATE asset SET mtime = ?, blake3 = ?, audio_blake3 = ?, chromaprint = ?, cddb_id = ?, itunes_store_id = ?, isrc = ?,
                    duration_ms = coalesce(?, duration_ms) WHERE id = ?""", (found["mtime"], blob("blake3"), blob("audio_blake3"), found["chromaprint"],
                    found["cddb_id"], found["itunes_store_id"], found["isrc"], found["duration_ms"], id))
                db.execute("INSERT OR REPLACE INTO asset_probe(asset_id, probe) VALUES (?, jsonb(?))", (id, json.dumps(found["probe"], ensure_ascii=False)))
    print(*(f"not found: {p}" for p in missing), *(f"failed: {f}" for f in failed), sep="\n", end="\n" if missing or failed else "")
    print(f"{len(todo) - len(failed)} files read, {len(missing)} not found, {len(failed)} failed")
    return not missing and not failed


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Fill in what the library knows of its files.")
    parser.add_argument("--library", type=Path, default=HERE.parent / "data/library.db")
    parser.add_argument("--media", type=Path, default=Path("~/Desktop/amusic/AJGiTunes"), help="the media root")
    parser.add_argument("--again", action="store_true", help="look at every file again")
    args = parser.parse_args()
    if not args.library.exists():
        sys.exit(f"no library at {args.library}")
    sys.exit(not main(args.library, args.media.expanduser(), args.again))
