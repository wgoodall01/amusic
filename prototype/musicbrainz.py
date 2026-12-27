# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Load what we need of MusicBrainz into DuckDB, as a reference to look things up in.

    uv run prototype/musicbrainz.py data/musicbrainz/mbdump.tar.bz2 data/musicbrainz.duckdb
    uv run prototype/musicbrainz.py views data/musicbrainz.duckdb       only runs musicbrainz.sql again

The tables of the schema `main` have what is in the dump. What we add ourselves is in the schema `amusic`: see musicbrainz.sql.

The dump is at https://data.metabrainz.org/pub/musicbrainz/data/fullexport/ and its core data is CC0.
It is PostgreSQL's own text format, one file for each table, and we read it once from start to end.
"""
import shutil, sys, tarfile, tempfile, time
from pathlib import Path

import duckdb

DATES = "begin_year begin_month begin_day end_year end_month end_day"
LINKED = "id link entity0 entity1 edits_pending last_updated link_order entity0_credit entity1_credit"
# The columns of each table, in the order of the dump: see admin/sql/CreateTables.sql in musicbrainz-server
TABLES = {
    "artist": f"id gid name sort_name {DATES} type area gender comment edits_pending last_updated ended begin_area end_area",
    "artist_alias": f"id artist name locale edits_pending last_updated type sort_name {DATES} primary_for_locale ended",
    "artist_credit": "id name artist_count ref_count created edits_pending gid",
    "artist_type": "id name parent child_order description gid",
    "cdtoc": "id discid freedb_id track_count leadout_offset track_offset created",
    "isrc": "id recording isrc source edits_pending created",
    "l_artist_recording": LINKED, "l_artist_release": LINKED, "l_artist_work": LINKED, "l_recording_work": LINKED, "l_work_work": LINKED,
    "link": f"id link_type {DATES} attribute_count created ended",
    "link_attribute": "link attribute_type created",
    "link_attribute_credit": "link attribute_type credited_as",
    "link_attribute_text_value": "link attribute_type text_value",
    "link_attribute_type": "id parent root child_order gid name description last_updated",
    "link_type": "id parent child_order gid entity_type0 entity_type1 name description link_phrase reverse_link_phrase long_link_phrase "
                 "last_updated is_deprecated has_dates entity0_cardinality entity1_cardinality",
    "medium_cdtoc": "id medium cdtoc edits_pending last_updated",
    "medium": "id release position format name edits_pending last_updated track_count gid",
    "recording": "id gid name artist_credit length comment edits_pending last_updated video",
    "release": "id gid name artist_credit release_group status packaging language script barcode comment edits_pending quality last_updated",
    "release_country": "release country year month day",
    "release_unknown_country": "release year month day",
    "track": "id gid recording medium position number name artist_credit length edits_pending last_updated is_data_track",
    "work": "id gid name type comment edits_pending last_updated",
    "work_alias": f"id work name locale edits_pending last_updated type sort_name {DATES} primary_for_locale ended",
    "work_attribute": "id work work_attribute_type work_attribute_type_allowed_value work_attribute_text",
    "work_attribute_type": "id name comment free_text parent child_order description gid",
    "work_attribute_type_allowed_value": "id work_attribute_type value parent child_order description gid",
    "work_type": "id name parent child_order description gid",
}
DROP = {"edits_pending", "last_updated", "created", "child_order", "description", "gender", "begin_area", "end_area", "packaging", "script",
        "barcode", "quality", "cardinality", "free_text", "is_data_track", "primary_for_locale"}
TEXT = {"name", "sort_name", "comment", "number", "locale", "entity0_credit", "entity1_credit", "credited_as", "text_value", "value",
        "work_attribute_text", "gid", "isrc", "discid", "freedb_id", "track_offset", "entity_type0", "entity_type1", "link_phrase", "reverse_link_phrase", "long_link_phrase"}

# What people see. An id is a row of this dump; a gid is MusicBrainz's own permanent id, its MBID. amusic.plain() is a name without case, accents or punctuation, to search by.
FINAL = r"""
CREATE TABLE artist AS
SELECT a.id, a.gid, a.name, a.sort_name, t.name AS kind, a.begin_year, a.end_year, a.comment, amusic.plain(a.name) AS plain
FROM raw.artist a LEFT JOIN raw.artist_type t ON t.id = a.type;

CREATE TABLE artist_alias AS SELECT artist AS artist_id, name, amusic.plain(name) AS plain FROM raw.artist_alias;

CREATE TABLE work AS
SELECT w.id, w.gid, w.name, t.name AS kind, w.comment,
    (SELECT string_agg(DISTINCT v.value, ', ') FROM raw.work_attribute a JOIN raw.work_attribute_type k ON k.id = a.work_attribute_type
        JOIN raw.work_attribute_type_allowed_value v ON v.id = a.work_attribute_type_allowed_value WHERE a.work = w.id AND k.name = 'Key') AS key,
    amusic.plain(w.name) AS plain
FROM raw.work w LEFT JOIN raw.work_type t ON t.id = w.type;

CREATE TABLE work_alias AS SELECT work AS work_id, name, amusic.plain(name) AS plain FROM raw.work_alias;

-- role: composer, librettist, writer (music or words, not said which), arranger, orchestrator, ...
-- MusicBrainz has a separate role, the one with this gid, for the words of a song. To us that is a librettist too.
CREATE TABLE work_credit AS
SELECT l.entity1 AS work_id, CASE WHEN k.gid = '3e48faba-ec01-47fd-8e89-30e81161661c' THEN 'librettist' ELSE k.name END AS role, l.entity0 AS artist_id, a.name AS artist, n.begin_year, n.end_year
FROM raw.l_artist_work l JOIN raw.link n ON n.id = l.link JOIN raw.link_type k ON k.id = n.link_type JOIN raw.artist a ON a.id = l.entity0;

CREATE TABLE link_words AS
SELECT x.link, string_agg(coalesce(c.credited_as, t.name), ', ') AS words
FROM raw.link_attribute x JOIN raw.link_attribute_type t ON t.id = x.attribute_type
LEFT JOIN raw.link_attribute_credit c ON c.link = x.link AND c.attribute_type = x.attribute_type GROUP BY 1;

-- relation: 'parts' (work_id contains other_id, in order of position), 'arrangement', 'based on', 'other version', ...
CREATE TABLE work_link AS
SELECT l.entity0 AS work_id, k.name AS relation, l.entity1 AS other_id, l.link_order AS position, w.words
FROM raw.l_work_work l JOIN raw.link n ON n.id = l.link JOIN raw.link_type k ON k.id = n.link_type LEFT JOIN link_words w ON w.link = l.link;

CREATE TABLE release_year AS
SELECT release AS id, min(year) AS year FROM (SELECT release, year FROM raw.release_country UNION ALL SELECT release, year FROM raw.release_unknown_country) GROUP BY 1;

CREATE TABLE release AS
SELECT r.id, r.gid, r.name, c.name AS artist, y.year, r.comment, amusic.plain(r.name) AS plain
FROM raw.release r LEFT JOIN raw.artist_credit c ON c.id = r.artist_credit LEFT JOIN release_year y ON y.id = r.id;

CREATE TABLE track AS
SELECT m.release AS release_id, m.position AS disc, t.position, t.name, t.recording AS recording_id, t.length AS ms
FROM raw.track t JOIN raw.medium m ON m.id = t.medium;

CREATE TABLE recording AS
SELECT r.id, r.gid, r.name, c.name AS artist, r.length AS ms, r.comment, y.year AS first_released, amusic.plain(r.name) AS plain
FROM raw.recording r LEFT JOIN raw.artist_credit c ON c.id = r.artist_credit
LEFT JOIN (SELECT recording_id, min(year) AS year FROM track JOIN release_year y ON y.id = release_id GROUP BY 1) y ON y.recording_id = r.id;

-- role: conductor, vocal, instrument, performing orchestra, ...; detail: 'soprano vocals', 'piano'; years: when it was recorded
CREATE TABLE recording_credit AS
SELECT l.entity1 AS recording_id, k.name AS role, w.words AS detail, l.entity0 AS artist_id, a.name AS artist, n.begin_year, n.end_year
FROM raw.l_artist_recording l JOIN raw.link n ON n.id = l.link JOIN raw.link_type k ON k.id = n.link_type
JOIN raw.artist a ON a.id = l.entity0 LEFT JOIN link_words w ON w.link = l.link;

CREATE TABLE release_credit AS
SELECT l.entity1 AS release_id, k.name AS role, w.words AS detail, l.entity0 AS artist_id, a.name AS artist, n.begin_year, n.end_year
FROM raw.l_artist_release l JOIN raw.link n ON n.id = l.link JOIN raw.link_type k ON k.id = n.link_type
JOIN raw.artist a ON a.id = l.entity0 LEFT JOIN link_words w ON w.link = l.link;

-- which work a recording performs. detail: live, cover, partial, instrumental
CREATE TABLE recording_work AS
SELECT l.entity0 AS recording_id, l.entity1 AS work_id, w.words AS detail, n.begin_year, n.end_year
FROM raw.l_recording_work l JOIN raw.link n ON n.id = l.link LEFT JOIN link_words w ON w.link = l.link;

-- Exact ids to match a file by: an ISRC names a recording, and a CD's track offsets name a disc of a release
CREATE TABLE isrc AS SELECT DISTINCT isrc, recording AS recording_id FROM raw.isrc;

CREATE TABLE disc AS
SELECT DISTINCT t.track_offset AS offsets, t.leadout_offset AS leadout, m.release AS release_id, m.position AS disc
FROM raw.cdtoc t JOIN raw.medium_cdtoc c ON c.cdtoc = t.id JOIN raw.medium m ON m.id = c.medium;
DROP TABLE link_words; DROP TABLE release_year;
"""
INDEXES = """work(id) work(plain) work_alias(plain) work_alias(work_id) work_credit(work_id) work_credit(artist_id) work_link(work_id) work_link(other_id)
artist(id) artist(plain) artist_alias(plain) recording(id) recording(plain) recording_credit(recording_id) recording_work(recording_id) recording_work(work_id)
release(id) release(plain) release_credit(release_id) track(release_id) track(recording_id) isrc(isrc) disc(offsets)""".split()


OURS = Path(__file__).with_suffix(".sql").read_text()


def views(path):
    """Make what is ours in the database, or make it again. The dump's tables stay as they are."""
    with duckdb.connect(str(path)) as db:
        db.execute("BEGIN; DROP MACRO IF EXISTS main.plain;" + OURS + "COMMIT")


def main(dump, out):
    if Path(out).exists():
        sys.exit(f"{out} is already there")
    start, left = time.time(), set(TABLES)
    say = lambda what: print(f"{time.time() - start:6.0f}s  {what}", flush=True)
    raw = Path(out).with_suffix(".raw")
    raw.unlink(missing_ok=True)
    part = Path(out).with_suffix(".part")
    part.unlink(missing_ok=True)
    db = duckdb.connect(str(part))
    db.execute(OURS.split("CREATE OR REPLACE TABLE")[0])
    db.execute("SET preserve_insertion_order = false")
    db.execute(f"ATTACH '{raw}' AS dump; CREATE SCHEMA dump.raw")
    with tempfile.TemporaryDirectory(dir=Path(out).parent) as folder, tarfile.open(dump, "r|*") as tar:
        for member in tar:
            table = member.name.removeprefix("mbdump/")
            if table not in left:
                continue
            path = Path(folder) / table
            with path.open("wb") as f:
                shutil.copyfileobj(tar.extractfile(member), f, 1 << 22)
            names = TABLES[table].split()
            with path.open("rb") as f:  # other years' dumps have a column more or fewer, after the ones we use
                there = f.readline().count(b"\t") + 1
            names += [f"extra{i}" for i in range(there - len(names))]
            # A backslash is written as \\ and a tab as \t. Nothing else needs undoing in a name.
            kept = [(f"replace(replace({n}, '\\t', ' '), '\\\\', '\\') AS {n}" if n in TEXT else f"TRY_CAST({n} AS BIGINT) AS {n}")
                    for n in names if n not in DROP and not n.startswith("extra") and not n.endswith("cardinality") and n not in ("ended", "video", "is_deprecated", "has_dates")]
            columns = "{" + ", ".join(f"'{n}': 'VARCHAR'" for n in names) + "}"
            db.execute(f"""CREATE TABLE dump.raw.{table} AS SELECT {', '.join(kept)} FROM read_csv('{path}', delim='\t', header=false, auto_detect=false, null_padding=true,
                quote='', escape='', nullstr='\\N', columns={columns}, max_line_size=10000000)""")
            path.unlink()
            left.discard(table)
            say(f"{table}: {db.execute(f'SELECT count(*) FROM dump.raw.{table}').fetchone()[0]:,}")
            if not left:
                break
    if left:
        sys.exit(f"not in the dump: {', '.join(sorted(left))}")
    for statement in FINAL.replace("raw.", "dump.raw.").split(";\n"):
        if statement.strip():
            db.execute(statement)
            say(statement.strip().splitlines()[0][:70] if not statement.strip().startswith("--") else statement.strip().splitlines()[1])
    for i, index in enumerate(INDEXES):
        db.execute(f"CREATE INDEX i{i} ON {index.replace('(', ' (')}")
    db.execute("DETACH dump")
    db.close()
    views(part)
    raw.unlink()
    part.rename(out)
    say(f"{out}: {Path(out).stat().st_size / 1e9:.1f} GB")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    views(sys.argv[2]) if sys.argv[1] == "views" else main(*sys.argv[1:])
