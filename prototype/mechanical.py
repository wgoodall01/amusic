# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Make a library by rules alone, with no agents: see Without agents in the README.

    uv run prototype/scan_media.py MEDIA data/mechanical/files.parquet      first, to read the files
    uv run prototype/mechanical.py FILE                                     FILE doesn't exist yet

identify.sql finds each file in MusicBrainz, and mechanical.sql makes works, albums and taggings of that. This runs them and writes the library.
What they worked out stays in data/mechanical/work.duckdb, to look at.
"""
import argparse, collections, sqlite3, sys, time
from pathlib import Path

import duckdb

from vocabulary import load, new_id

HERE = Path(__file__).parent
DATA = HERE.parent / "data"


def work_out(files, musicbrainz, itunes, out):
    """Run the SQL, and return the database that it leaves."""
    for old in (out, Path(f"{out}.wal")):
        old.unlink(missing_ok=True)
    db = duckdb.connect(str(out))
    db.execute("SET memory_limit = '14GB'; SET preserve_insertion_order = false")
    db.execute(f"ATTACH '{musicbrainz}' AS mb (READ_ONLY); ATTACH '{itunes}' AS it (READ_ONLY); CREATE VIEW files AS FROM '{files}'")
    for name in ("identify.sql", "mechanical.sql"):
        start = time.time()
        for statement in duckdb.extract_statements((HERE / name).read_text()):
            db.execute(statement)
        print(f"{name}: {time.time() - start:.0f} s", flush=True)
    return db


def write(found, library):
    """Put it all in a new library. Returns why any taggings were refused, and how many."""
    db = sqlite3.connect(library)
    db.execute("PRAGMA foreign_keys = ON")
    db.executescript((HERE / "schema.sql").read_text())
    known = load(db)
    node = {}
    rows = lambda sql: found.execute(sql).fetchall()

    assets = {}
    for id, path, title, ms, cddb, store, isrc in rows("SELECT id, path, coalesce(title, regexp_replace(path, '^.*/', '')), ms, cddb, store_id, isrc FROM song"):
        assets[id] = new_id("ast")
        # import_media.py looks at a file whose mtime differs, so 0 means not yet
        db.execute("INSERT INTO asset(id, path, mtime, title, duration_ms, cddb_id, itunes_store_id, isrc) VALUES (?, ?, 0, ?, ?, ?, ?, ?)", (assets[id], path, title, ms, cddb, store, isrc))
    # Parents first
    for name, kind, parent, position, title, file in rows("""WITH RECURSIVE down AS (SELECT node, 0 AS depth FROM node WHERE parent IS NULL UNION ALL SELECT n.node, d.depth + 1 FROM node n JOIN down d ON d.node = n.parent)
            SELECT n.node, n.kind, n.parent, n.position, n.name, n.file FROM node n JOIN down d USING (node) ORDER BY d.depth, n.parent, n.position"""):
        node[name] = new_id(kind)
        if kind == "wrk":
            db.execute("INSERT INTO work(id, parent_id, position, name) VALUES (?, ?, ?, ?)", (node[name], node.get(parent), position, title))
        else:
            db.execute("INSERT INTO rec(id, parent_id, position, name, asset_id) VALUES (?, ?, ?, ?, ?)", (node[name], node.get(parent), position, title, assets.get(file)))
    db.executemany("INSERT INTO rec_work VALUES (?, ?, ?)", [(node[rec], position, node[work]) for rec, position, work in rows(
        "SELECT rec, row_number() OVER (PARTITION BY rec ORDER BY min(position), work), work FROM play GROUP BY rec, work")])

    refused = collections.Counter()

    def tagging(at, attr, tag=None, value=None, note=None):
        try:
            db.execute("INSERT INTO tagging VALUES (?, ?, ?, ?, ?)", (at, known[attr] if attr else None, tag, value, note))
        except sqlite3.IntegrityError as e:
            refused[f"{attr or 'tag'}: {e}"] += 1

    def person(kind, name, sort_name=None):
        if (kind, name) not in known:
            known[kind, name] = new_id("tag")
            db.execute("INSERT INTO tag(id, kind, name, sort_name, inheritable) VALUES (?, ?, ?, ?, 1)", (known[kind, name], kind, name, sort_name))
        return known[kind, name]

    for kind, name, sort_name, gid, born in rows("SELECT kind, name, sort_name, gid, born FROM person ORDER BY artist_id"):
        id = person(kind, name, sort_name if sort_name != name else None)
        tagging(id, "mbid", value=str(gid))
        if born and born > 0:
            tagging(id, "born", value=f"{born:04}")
    for at, attr, tag, value, note in rows("SELECT node, attr, tag, value, note FROM fact ORDER BY node, attr, tag, value"):
        if tag and tag[0] not in ("person", "group") and tuple(tag) not in known:
            refused[f"no such tag: {tag}"] += 1
        else:
            tagging(node[at], attr, tag and (person(*tag) if tag[0] in ("person", "group") else known[tuple(tag)]), None if value is None else str(value), note)
    db.commit()
    return db, refused


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("library", type=Path)
    args.add_argument("--files", type=Path, default=DATA / "mechanical/files.parquet")
    args.add_argument("--musicbrainz", type=Path, default=DATA / "musicbrainz.duckdb")
    args.add_argument("--itunes", type=Path, default=DATA / "itunes.duckdb")
    a = args.parse_args()
    if a.library.exists():
        sys.exit(f"{a.library} is there already")
    found = work_out(a.files, a.musicbrainz, a.itunes, DATA / "mechanical/work.duckdb")
    for how, n in found.execute("SELECT how, count(*) FROM found GROUP BY 1 ORDER BY 2 DESC").fetchall():
        print(f"{n:6}  {how}")
    db, refused = write(found, a.library)
    for table in ("asset", "work", "rec", "rec_work", "tag", "tagging"):
        print(f"{db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]:6}  {table}")
    for why, n in refused.most_common():
        print(f"left out {n}: {why}")
