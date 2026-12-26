# /// script
# requires-python = ">=3.13"
# ///
"""Turns a prototype's library.db into a library for the app.

Usage: uv run prototype/to_library.py data/library.db _data/app/library "My music"

The app has the same tables, but its own kind of id. The new ids keep the times of the old ones, and
their order. Attributes get the names they have there. Then restart the app, or ask it to refresh its libraries.
"""

import pathlib
import re
import secrets
import sqlite3
import sys
import time

SCHEMA = pathlib.Path(__file__).parent.parent / "pkg/api/migrations/library/0001_library.sql"
BASE62 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
BASE32 = "0123456789abcdefghjkmnpqrstvwxyz"
# In an order that suits the foreign keys and triggers. A work's parent may come later
TABLES = ["work", "asset", "asset_probe", "rec", "rec_work", "tag", "tag_implies", "tagging", "playlist"]


def app_id(kind, ms, random):
    """A UUIDv7 in base32, as derepo writes it. random has 74 bits."""
    uuid = ms << 80 | 7 << 76 | (random >> 62) << 64 | 0b10 << 62 | random & (1 << 62) - 1
    return f"{kind}_" + "".join(BASE32[uuid >> shift & 31] for shift in range(125, -1, -5))


def convert(value):
    """An id from the prototype: 8 characters of time and 8 of randomness. Anything else stays the same."""
    if not isinstance(value, str) or not re.fullmatch(r"(wrk|rec|ast|tag|ply)_[0-9A-Za-z]{16}", value):
        return value
    ms, random = 0, 0
    for a, b in zip(value[4:12], value[12:]):
        ms, random = ms * 62 + BASE62.index(a), random * 62 + BASE62.index(b)
    return app_id(value[:3], ms, random << 74 - 48)


def main(source, folder, name):
    old = sqlite3.connect(f"file:{pathlib.Path(source).resolve()}?mode=ro", uri=True)
    id = app_id("lib", time.time_ns() // 10**6, secrets.randbits(74))
    pathlib.Path(folder).mkdir(parents=True, exist_ok=True)
    draft, path = pathlib.Path(folder, f".draft-{id}.db"), pathlib.Path(folder, f"{id}.db")

    new = sqlite3.connect(draft, autocommit=True)
    new.execute("PRAGMA foreign_keys = ON")
    new.executescript("BEGIN; PRAGMA defer_foreign_keys = ON;" + SCHEMA.read_text() + "PRAGMA user_version = 1;")
    new.execute("INSERT INTO library(id, name, created_at) VALUES (1, ?, strftime('%Y-%m-%d %H:%M:%f', 'now'))", (name,))
    # What goes in each table. The app makes its own attributes, and an mbid says there what it is the id of
    source = dict.fromkeys(TABLES, "*") | {"tagging": """node_id, (SELECT CASE name WHEN 'composer' THEN name WHEN 'mb_release' THEN 'eid_mb_release' WHEN 'mbid' THEN
        CASE substr(node_id, 1, 3) WHEN 'wrk' THEN 'eid_mb_work' WHEN 'tag' THEN 'eid_mb_artist'
        ELSE CASE WHEN EXISTS (SELECT 1 FROM rec WHERE id = node_id AND asset_id IS NOT NULL) THEN 'eid_mb_recording' ELSE 'eid_mb_release' END END
        ELSE '_' || name END FROM attr WHERE id = attr_id) AS attr, tag_id, value, note"""}
    for table in TABLES:
        rows = old.execute(f"SELECT {source[table]} FROM {table}")
        columns = [column[0] for column in rows.description]
        insert = f"INSERT INTO {table}({', '.join(columns)}) VALUES ({', '.join('?' * len(columns))})"
        new.executemany(insert, ([convert(value) for value in row] for row in rows))
    new.execute("COMMIT")

    for table in TABLES:
        count = f"SELECT count(*) FROM {table}"
        (before,), (after,) = old.execute(count).fetchone(), new.execute(count).fetchone()
        assert before == after, f"{table} had {before} rows, and now has {after}"
        print(f"{after:6} {table}")
    assert new.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
    new.close()
    draft.rename(path)
    print(path)


if __name__ == "__main__":
    main(*sys.argv[1:])
