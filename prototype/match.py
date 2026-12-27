# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Find the MusicBrainz release of every CD in a library by the lengths of its tracks: see Matching releases in the README.

    uv run prototype/scan_media.py MEDIA data/tagging/files.parquet     first, to read the files
    uv run prototype/match.py data/tagging/tagging.db                   made again from nothing each time

The first run makes MusicBrainz's fingerprints too, next to its database (fingerprint.sql). match.sql does the rest. This runs them,
times each step, and says what came out. --check also matches CDs that don't exist, to see how often it's wrong.
"""
import argparse, re, time
from pathlib import Path

import duckdb

HERE = Path(__file__).parent
DATA = HERE.parent / "data"


def run(db, sql, say=print):
    """Run each step of a file. Returns the seconds each took."""
    took = {}
    for step in re.split(r"^-- step: ", sql, flags=re.M)[1:]:
        name, body = step.split("\n", 1)
        start = time.time()
        for part in range(8) if "getvariable('part')" in body else [0]:
            db.execute(f"SET VARIABLE part = {part}")
            for statement in duckdb.extract_statements(body):
                db.execute(statement)
        took[name] = time.time() - start
        say(f"{took[name]:6.2f} s  {name}")
    return took


def fingerprint(musicbrainz, say=print):
    """MusicBrainz's track lengths, made if they aren't there yet."""
    out = Path(musicbrainz).with_name(Path(musicbrainz).stem + "_fingerprint.duckdb")
    if not out.exists():
        part = out.with_suffix(".part")
        part.unlink(missing_ok=True)
        with duckdb.connect(str(part)) as db:
            db.execute("SET memory_limit = '14GB'; SET preserve_insertion_order = false")
            db.execute(f"ATTACH '{musicbrainz}' AS mb (READ_ONLY)")
            run(db, (HERE / "fingerprint.sql").read_text(), say)
        part.rename(out)
    return out


def match(out, files, musicbrainz, itunes, library="AJGiTunes", check=False, say=print):
    prints = fingerprint(musicbrainz, say)
    for old in (Path(out), Path(f"{out}.wal")):
        old.unlink(missing_ok=True)
    db = duckdb.connect(str(out))
    db.execute("SET memory_limit = '14GB'; SET preserve_insertion_order = false")
    db.execute(f"ATTACH '{musicbrainz}' AS mb (READ_ONLY); ATTACH '{prints}' AS fp (READ_ONLY); ATTACH '{itunes}' AS it (READ_ONLY)")
    db.execute("SET VARIABLE files = ?", [str(files)])
    db.execute("SET VARIABLE library = ?", [library])
    took = run(db, (HERE / "match.sql").read_text(), say)
    if check:
        took |= run(db, (HERE / "match_check.sql").read_text(), say)
    odd = db.execute("SELECT count(*) FROM file_match JOIN unit USING (unit) WHERE unit.confidence < file_match.confidence OR (file_match.confidence = 'ai') AND lane != 'expensive agent'").fetchone()[0]
    files, given = db.execute("SELECT (SELECT count(*) FROM file), (SELECT sum(files) FROM unit)").fetchone()
    assert not odd and files == given, f"{odd} files in the wrong lane, {files} files but {given} in units"
    db.execute("CREATE TABLE timing(step VARCHAR, seconds DOUBLE)")
    db.executemany("INSERT INTO timing VALUES (?, ?)", list(took.items()))
    return db


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("out", type=Path)
    args.add_argument("--files", type=Path, default=DATA / "tagging/files.parquet")
    args.add_argument("--musicbrainz", type=Path, default=DATA / "musicbrainz.duckdb")
    args.add_argument("--itunes", type=Path, default=DATA / "itunes.duckdb")
    args.add_argument("--library", default="AJGiTunes", help="the library's folder, as iTunes' locations have it")
    args.add_argument("--check", action="store_true")
    a = args.parse_args()
    db = match(a.out, a.files, a.musicbrainz, a.itunes, a.library, a.check)
    print(db.sql("SELECT confidence, count(*) AS files, round(100 * files / sum(files) OVER (), 1) AS percent, count(DISTINCT disc_id) AS discs FROM file_match GROUP BY 1 ORDER BY 1"))
    print(db.sql("SELECT lane, count(*) AS releases, sum(discs)::INT AS discs, sum(files)::INT AS files FROM unit GROUP BY 1 ORDER BY 1"))
