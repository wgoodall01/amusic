# Tagging, version 2: find the release first

Status on 2026-12-27: matching is built, and has run on two libraries. The AI steps aren't built: what is *proposed* says so.
The code is in [`prototype`](prototype/README.md): `scan_media.py`, `fingerprint.sql`, `match.sql`, `match_check.sql` and `match.py`.
The SQL here is copied from there, and those files win if they differ.

# The idea

Agents used to do most of the tagging. Two things make that unnecessary:

1. **The unit of tagging is the release.** First find which MusicBrainz release some files are. Then add works, people and
   dates to that release.
2. **A CD's track lengths identify it.** MusicBrainz has them for 5.9 million discs, and plain SQL can compare a library with
   all of them in seconds.

So SQL does nearly everything, and agents only look at what it isn't sure of.

# Results

The limits were chosen on AJG, and were the same for CVG.

| Confidence | AJG tracks | | CVG tracks | | Next |
|---|--:|--:|--:|--:|---|
| exact | 7,480 | 63.3% | 4,837 | 70.7% | accept |
| high | 2,667 | 22.6% | 844 | 12.3% | accept |
| medium | 416 | 3.5% | 324 | 4.7% | cheap agent |
| low | 351 | 3.0% | 276 | 4.0% | cheap agent |
| ai | 910 | 7.7% | 564 | 8.2% | expensive agent |
| **All** | **11,824** | | **6,845** | | |

| | AJG | CVG |
|---|--:|--:|
| **No AI** | **10,147 (85.8%)** | **5,681 (83.0%)** |
| Cheap agent | 767 (6.5%), 126 releases | 600 (8.8%), 78 releases |
| Expensive agent | 910 (7.7%), 79 albums | 564 (8.2%), 155 albums |

CVG's 155 are small, as its album names are often works, and one CD has several.

## How often is it wrong?

- **Made-up CDs.** `--check` makes 5 CDs for each real one, of lengths taken from other CDs. Any match is wrong. None of 5,060 (AJG) or
  3,230 (CVG) came out exact or high.
- **Names.** Lengths alone make a match of 3 tracks or more, so names are a separate check. Of the accepted discs, 797 of 803 (AJG) and 445 of 462
  (CVG) have clearly similar names. The others were read one by one. They are the same music under other names, but for one CVG disc
  without any tags, which can't be told.
- **ISRCs**, which matching doesn't use. On AJG, 54 of 54 agree for exact and 23 of 28 for high. The other 5 have the same titles. CVG has none.
- **Medium and low need their check.** Of those with 3 tracks or more, about 3 of 84 look wrong on AJG, and about 17 of 63 on CVG. All of
  CVG's have 3 to 5 known tracks.

**Editions are the weak spot.** Of the accepted discs, 457 of 803 (AJG) and 145 of 462 (CVG) fit more than one release about equally well. The
music is right, but the edition is a guess.

## Time

| Step | AJG | CVG |
|---|--:|--:|
| Read the tags of every file | 18 s | 11 s |
| Fingerprint MusicBrainz, once for each dump | 14 s | 0 s |
| Group and fingerprint our CDs | under 0.1 s | under 0.1 s |
| Compare with all of MusicBrainz | 3.0 s | 3.4 s |
| Compare what is left, cut differently | 1.2 s | 1.1 s |
| Choose editions, and queue | 0.6 s | 0.5 s |

## What CVG taught us

The first run left 20.4% of CVG unmatched. Its tags number tracks from 1 for each *work*, not for each CD. Files with a table of contents also
say their real number (`iTunes_CDDB_TrackNumber`), so that is now used first. This was a bug fix: no limit changed, and AJG's results stayed the same.

# The pipeline

```
files ─ scan_media.py ─► files.parquet ─┐
iTunes XML ─ itunes.py ─► itunes.duckdb ─┼─► match.sql ─► tagging.db ─► accept / cheap agent / expensive agent
MusicBrainz dump ─ musicbrainz.py ─► musicbrainz.duckdb ─ fingerprint.sql ─► musicbrainz_fingerprint.duckdb ─┘
```

```sh
uv run prototype/scan_media.py MEDIA data/tagging/files.parquet
uv run prototype/itunes.py "iTunes Library.xml" data/itunes.duckdb
uv run prototype/match.py data/tagging/tagging.db --library AJGiTunes --check
```

`tagging.db` is made from nothing on each run. The others are attached to it, read-only:

```sql
ATTACH 'data/musicbrainz.duckdb' AS mb (READ_ONLY);
ATTACH 'data/musicbrainz_fingerprint.duckdb' AS fp (READ_ONLY);
ATTACH 'data/itunes.duckdb' AS it (READ_ONLY);
```

## 1. Read the files

DuckDB can't read the tags of an m4a, so `scan_media.py` does this one step. What matters most is each track's **exact length in samples**. iTunes
writes that down for gapless playback (`iTunSMPB`), and lossless files have it anyway. Other files are estimates, up to 3 sectors off.
A CD is cut into sectors of 588 samples, 75 to the second.

## 2. Group files into CDs

The first of these that a file has:

1. **`toc`**: the CD's table of contents. It also gives the length of tracks that we don't have.
2. **`gracenote`**: Gracenote's id. MusicBrainz doesn't know it, but every file from one CD has the same.
3. **`album`**: album, disc number and track count. Not the folder, as iTunes makes one for each artist.

One key can be many CDs. iTunes added each in order, so where the track number doesn't go up, another CD starts.

**Missing tracks** are known, as the ids say how many tracks the CD has. **Numbers that make no sense** on a whole CD are ignored, and its lengths are
compared in order of size.

```sql
-- A table of contents or Gracenote's id names the CD. Without either, it's the album, the disc number and the track count
-- (not the folder: iTunes has one for each artist, so a CD can be in many). That can be many CDs, or one CD twice.
-- iTunes added each CD in order, so a track number that isn't higher than the last starts another.
-- People renumber tracks, from 1 for each work say. iTunes_CDDB_TrackNumber comes with a table of contents, and is the number on the CD.
CREATE TABLE disc_file AS
WITH keyed AS (SELECT id, coalesce(toc_track, track) AS track, date_added, samples, exact, toc, cd_tracks, track_count,
        CASE WHEN toc IS NOT NULL THEN 'toc' WHEN cd IS NOT NULL THEN 'gracenote' ELSE 'album' END AS grouped_by,
        CASE WHEN toc IS NOT NULL THEN toc::VARCHAR WHEN cd IS NOT NULL THEN cd ELSE concat_ws('|', coalesce(album, folder), coalesce(disc, 1), coalesce(cddb, track_count::VARCHAR, '')) END AS key
    FROM file WHERE samples > 0),
counted AS (SELECT *, count(*) OVER k AS files, count(track) OVER k AS numbered, count(DISTINCT track) OVER k AS numbers, coalesce(cd_tracks, track_count) AS expected FROM keyed WINDOW k AS (PARTITION BY key)),
starts AS (SELECT *, numbers < files AND files IS DISTINCT FROM expected AND numbered = files AS several,
        several AND coalesce(track <= lag(track) OVER (PARTITION BY key ORDER BY date_added, track, id), false) AS new FROM counted),
split AS (SELECT *, sum(new::INT) OVER (PARTITION BY key ORDER BY date_added, track, id ROWS UNBOUNDED PRECEDING) AS part FROM starts)
SELECT dense_rank() OVER (ORDER BY key, part) AS disc_id, id AS file_id, grouped_by, several, track, expected, samples, exact, toc FROM split;
```

## 3. Fingerprints

A fingerprint is a list with the length of each track, in samples. A missing track is `NULL`.

```sql
-- One list per disc, a length for each track of the CD, and NULL for the ones we don't have. If the numbers make no sense but
-- the CD is whole, the list is sorted instead, and so is what it's compared with.
CREATE TABLE disc AS
WITH d AS (SELECT disc_id, any_value(grouped_by) AS grouped_by, bool_or(several) AS split, count(*) AS files, count(DISTINCT track) AS numbers, max(track) AS last, max(expected) AS expected,
        bool_and(exact) AS exact, any_value(toc) AS toc, map_from_entries(list((track, samples)) FILTER (track IS NOT NULL AND ok)) AS by_track, list(samples ORDER BY samples) AS sorted
    FROM (SELECT *, count(*) OVER (PARTITION BY disc_id, track) = 1 AS ok FROM disc_file) GROUP BY 1)
SELECT disc_id, grouped_by, split, files, exact OR toc IS NOT NULL AS exact,
    toc IS NOT NULL OR (numbers = files AND last <= coalesce(expected, last)) AS ordered,
    CASE WHEN toc IS NOT NULL THEN len(toc) - 1 WHEN ordered THEN coalesce(expected, last) ELSE files END AS tracks,
    CASE WHEN toc IS NOT NULL THEN list_transform(range(1, len(toc)), lambda i: (toc[i + 1] - toc[i]) * 588)
        WHEN ordered THEN list_transform(range(1, tracks + 1), lambda i: by_track[i]) ELSE sorted END AS lengths
FROM d;
```

MusicBrainz's are made once for each dump, from its tables of contents (exact) and its track times (to the millisecond at best, often only to the second):

```sql
CREATE TABLE medium(release_id BIGINT, medium BIGINT, source VARCHAR, tracks BIGINT, lengths BIGINT[]);
INSERT INTO medium
SELECT DISTINCT release_id, disc, 'toc', len(o) - 1, list_transform(range(1, len(o)), lambda i: (o[i + 1] - o[i]) * 588)
FROM (SELECT release_id, disc, list_append(('[' || trim(offsets, '{}') || ']')::BIGINT[], leadout) AS o FROM mb.disc) WHERE len(o) > 1;
```

```sql
-- match.py runs this 8 times, for $part 0 to 7. All at once needs more than 13 GB of memory
INSERT INTO medium
SELECT release_id, disc, 'times', count(*), list((ms * 44.1)::BIGINT ORDER BY position) FROM mb.track WHERE release_id % 8 = getvariable('part')
GROUP BY 1, 2 HAVING count(ms) = count(*) AND min(position) = 1 AND max(position) = count(*);
```

## 4. Score

The error is the **root mean square** of the differences in seconds, over the tracks that we have. Any one or two lengths are on some release, so
short CDs need more:

| | 5 tracks or more | 3 or 4 tracks | 1 or 2 tracks |
|---|---|---|---|
| exact | same number of samples | same number of samples | |
| high | 1 s | | |
| medium | 3 s | 1 s | |
| low | 8 s | 3 s | 1 s, and the names are alike |

## 5. The join

This finds the least error for each CD, against everything. It isn't quadratic in practice:

| For AJG | Pairs |
|---|--:|
| Every CD with every medium | 7.5 billion |
| With as many tracks: a hash join | 301 million |
| And the longest track within 30 seconds | the only ones scored |

It needs no index, and no rounded fingerprints.

```sql
-- Every disc with every medium that has as many tracks. The longest track goes first, as it rules out nearly all of them.
-- Errors are in seconds. rms is the one that counts: the root of the mean square of the differences.
CREATE MACRO compare(ours) AS TABLE
WITH o AS (SELECT *, list_max(lengths) AS longest, list_position(lengths, longest) AS anchor FROM query_table(ours) WHERE list_max(lengths) > 0),
near AS (SELECT o.*, m.release_id, m.medium, m.source, CASE WHEN o.ordered THEN m.lengths ELSE list_sort(m.lengths) END AS theirs
    FROM o JOIN fp.medium m USING (tracks) WHERE abs(theirs[anchor] - longest) <= 30 * 44100),
off AS (SELECT * EXCLUDE (lengths, theirs, longest, anchor), list_filter(list_transform(list_zip(lengths, theirs), lambda x: (x[2] - x[1]) / 44100), lambda x: x IS NOT NULL) AS e FROM near),
error AS (SELECT * EXCLUDE (e), len(e) AS known, sqrt(list_avg(list_transform(e, lambda x: x * x))) AS rms, list_max(list_transform(e, lambda x: abs(x))) AS worst FROM off)
-- MusicBrainz's times are to the millisecond, and a sector is 13 of those. Less than half a sector off is the same number of samples
SELECT *, CASE WHEN known <= 2 THEN CASE WHEN rms <= 1 THEN 'low' END
    WHEN exact AND worst < 0.5 / 75 THEN 'exact'
    WHEN known <= 4 THEN CASE WHEN rms <= 1 THEN 'medium' WHEN rms <= 3 THEN 'low' END
    WHEN rms <= 1 THEN 'high' WHEN rms <= 3 THEN 'medium' WHEN rms <= 8 THEN 'low' END::confidence AS confidence
FROM error WHERE rms <= 8;

CREATE TABLE candidate AS
SELECT disc_id, release_id, medium, known, 0 AS shift, rms, worst, confidence, string_agg(DISTINCT source, '+') AS source
FROM (SELECT * FROM compare('disc') WHERE confidence IS NOT NULL QUALIFY rank() OVER (PARTITION BY disc_id, release_id, medium ORDER BY confidence, rms) = 1) GROUP BY ALL;
```

**Extra tracks, or one that differs.** What is left is compared again, moved along longer CDs. It never comes out above medium. It found 18 more CDs in AJG.

```sql
-- The same music can be on a CD with more tracks, or start later on it, and one track can be longer. So: at least 4 tracks in the same order, and
-- 60% of the disc, each within 3 seconds. Two of the three longest have to be there, which finds the media to look at. An agent always checks these.
CREATE MACRO align(ours) AS TABLE
WITH track AS (SELECT disc_id, i, length / 44.1 AS ms, count(*) OVER (PARTITION BY disc_id) AS had, row_number() OVER (PARTITION BY disc_id ORDER BY length DESC, i) AS size
    FROM (SELECT disc_id, unnest(range(1, tracks + 1)) AS i, unnest(lengths) AS length FROM query_table(ours) WHERE ordered) WHERE length IS NOT NULL),
anchor AS (SELECT *, (ms // 3000)::BIGINT + d AS bucket FROM track, (VALUES (-1), (0), (1)) near(d) WHERE size <= 3 AND had >= 4),
place AS (SELECT a.disc_id, t.release_id, t.disc AS medium, t.position - a.i AS shift FROM anchor a JOIN mb.track t ON t.ms // 3000 = a.bucket AND abs(t.ms - a.ms) <= 3000 GROUP BY ALL HAVING count(*) >= 2)
SELECT p.disc_id, p.release_id, p.medium, any_value(had) AS had, count(*) AS known, p.shift, sqrt(avg((t.ms - o.ms) ** 2)) / 1000 AS rms, max(abs(t.ms - o.ms)) / 1000 AS worst,
    CASE WHEN known >= 5 AND known >= 0.9 * any_value(had) AND rms <= 1 THEN 'medium' ELSE 'low' END::confidence AS confidence, 'aligned' AS source
FROM place p JOIN track o USING (disc_id) JOIN mb.track t ON t.release_id = p.release_id AND t.disc = p.medium AND t.position = o.i + p.shift AND abs(t.ms - o.ms) <= 3000
GROUP BY p.disc_id, p.release_id, p.medium, p.shift HAVING count(*) >= 4 AND count(*) >= 0.6 * any_value(had);

CREATE TABLE left_over AS SELECT * FROM disc WHERE disc_id NOT IN (SELECT disc_id FROM candidate WHERE known > 2);
INSERT INTO candidate BY NAME SELECT * EXCLUDE (had) FROM align('left_over')
QUALIFY known = max(known) OVER (PARTITION BY disc_id);
```

## 6. Choose the edition

```sql
-- Many releases can have the same CD. Of the ones that fit about as well as the best does, take one that we have most of, such as a box set,
-- then the one we have most CDs of, then the one whose names are most like ours. Names decide nothing else, except for discs of one
-- or two tracks: lengths alone say too little about those.
CREATE MACRO words(s) AS list_distinct(list_filter(string_split(trim(regexp_replace(strip_accents(lower(coalesce(s, ''))), '[^\p{L}\p{N}]+', ' ', 'g')), ' '), lambda w: len(w) > 3 AND w NOT IN
    ('allegro', 'andante', 'adagio', 'major', 'minor', 'orchestra', 'symphony', 'concerto', 'sonata', 'with', 'from', 'piano', 'violin', 'string', 'quartet', 'presto', 'largo', 'flat', 'sharp', 'moderato',
     'molto', 'vivace', 'troppo', 'orchestral', 'works', 'music', 'disc', 'philharmonic', 'trio', 'scherzo', 'finale', 'rondo', 'allegretto', 'lento')));
CREATE MACRO alike(a, b) AS len(list_intersect(a, b)) / greatest(1, least(len(a), len(b)));

CREATE TABLE match AS
WITH fair AS (SELECT * FROM candidate WINDOW d AS (PARTITION BY disc_id) QUALIFY confidence = min(confidence) OVER d AND rms <= min(rms) OVER d + 0.5),
parts AS (SELECT release_id, count(DISTINCT disc) AS media FROM mb.track WHERE release_id IN (SELECT release_id FROM fair) GROUP BY 1),
owned AS (SELECT release_id, count(DISTINCT medium) AS have FROM fair GROUP BY 1),
ours AS (SELECT disc_id, words(string_agg(concat_ws(' ', title, album, artist, composer), ' ')) AS w FROM disc_file JOIN file ON file.id = file_id GROUP BY 1),
theirs AS (SELECT release_id, disc AS medium, string_agg(name, ' ') AS titles FROM mb.track WHERE release_id IN (SELECT release_id FROM fair) GROUP BY 1, 2),
named AS (SELECT f.*, media, have, r.gid, r.name, r.artist, r.year, alike(ours.w, words(concat_ws(' ', r.name, r.artist, titles))) AS names
    FROM fair f JOIN parts USING (release_id) JOIN owned USING (release_id) JOIN ours USING (disc_id) JOIN mb.release r ON r.id = f.release_id LEFT JOIN theirs USING (release_id, medium))
SELECT *, count(*) OVER (PARTITION BY disc_id) AS editions FROM named WHERE known > 2 OR names >= 0.25
QUALIFY row_number() OVER (PARTITION BY disc_id ORDER BY known <= 2 AND names >= 0.5 DESC, have >= 0.7 * media DESC, CASE WHEN have >= 0.7 * media THEN have END DESC NULLS LAST, round(names, 1) DESC, rms, year NULLS LAST, release_id) = 1;
```

## 7. Roll up, and queue

```sql
-- A release is what gets tagged. What wasn't found goes by its folder and album. One doubtful CD makes the release doubtful
CREATE TABLE file_match AS
SELECT f.id AS file_id, d.disc_id, coalesce(d.grouped_by, 'none') AS grouped_by, coalesce(m.confidence, 'ai'::confidence) AS confidence, m.release_id, m.medium, m.rms, m.names,
    coalesce(m.gid, concat_ws(' | ', f.folder, f.album)) AS unit
FROM file f LEFT JOIN disc_file d ON d.file_id = f.id LEFT JOIN match m USING (disc_id);
CREATE TABLE unit AS
SELECT unit, any_value(release_id) AS release_id, count(*) AS files, count(DISTINCT disc_id) AS discs, max(confidence) AS confidence,
    CASE max(confidence) WHEN 'exact' THEN 'accept' WHEN 'high' THEN 'accept' WHEN 'ai' THEN 'expensive agent' ELSE 'cheap agent' END AS lane
FROM file_match GROUP BY 1;
```

A release is as sure as its least sure CD. The tables above count tracks by their own CD instead. By release, 9,611 tracks of AJG and 5,488 of CVG are
accepted at once, and the rest of the good ones wait for a doubtful CD.

# Schemas

## `tagging.db`

`match` and `file_match` are the results, and `unit` is the queue. `candidate` has every release that fits, for an agent to choose from.

```sql
CREATE TYPE confidence AS ENUM ('exact', 'high', 'medium', 'low', 'ai');
```

```sql
CREATE TABLE file(
    id BIGINT,
    path VARCHAR,
    samples BIGINT,
    sectors BIGINT,
    exact BOOLEAN,
    ms BIGINT,
    toc BIGINT[],
    toc_track BIGINT,
    cddb VARCHAR,
    cd VARCHAR,
    cd_tracks BIGINT,
    isrc VARCHAR,
    store_id BIGINT,
    store_album BIGINT,
    disc BIGINT,
    track BIGINT,
    "error" VARCHAR,
    folder VARCHAR,
    title VARCHAR,
    artist VARCHAR,
    album_artist VARCHAR,
    composer VARCHAR,
    album VARCHAR,
    genre VARCHAR,
    "year" BIGINT,
    track_count BIGINT,
    date_added TIMESTAMP
);
CREATE TABLE disc_file(
    disc_id BIGINT,
    file_id BIGINT,
    grouped_by VARCHAR,
    several BOOLEAN,
    track BIGINT,
    expected BIGINT,
    samples BIGINT,
    exact BOOLEAN,
    toc BIGINT[]
);
CREATE TABLE disc(
    disc_id BIGINT,
    grouped_by VARCHAR,
    split BOOLEAN,
    files BIGINT,
    exact BOOLEAN,
    ordered BOOLEAN,
    tracks BIGINT,
    lengths BIGINT[]
);
CREATE TABLE candidate(
    disc_id BIGINT,
    release_id BIGINT,
    medium BIGINT,
    known BIGINT,
    shift INTEGER,
    rms DOUBLE,
    worst DOUBLE,
    confidence confidence,
    "source" VARCHAR
);
CREATE TABLE "match"(
    disc_id BIGINT,
    release_id BIGINT,
    medium BIGINT,
    known BIGINT,
    shift INTEGER,
    rms DOUBLE,
    worst DOUBLE,
    confidence confidence,
    "source" VARCHAR,
    media BIGINT,
    have BIGINT,
    gid VARCHAR,
    "name" VARCHAR,
    artist VARCHAR,
    "year" BIGINT,
    "names" DOUBLE,
    editions BIGINT
);
CREATE TABLE file_match(
    file_id BIGINT,
    disc_id BIGINT,
    grouped_by VARCHAR,
    confidence confidence,
    release_id BIGINT,
    medium BIGINT,
    rms DOUBLE,
    "names" DOUBLE,
    unit VARCHAR
);
CREATE TABLE unit(
    unit VARCHAR,
    release_id BIGINT,
    files BIGINT,
    discs BIGINT,
    confidence confidence,
    lane VARCHAR
);
CREATE TABLE timing(
    step VARCHAR,
    "seconds" DOUBLE
);
```

`left_over` has the columns of `disc`. `--check` adds `pool` and the `decoy` tables.

## `musicbrainz_fingerprint.duckdb`

```sql
CREATE TABLE medium(
    release_id BIGINT,
    medium BIGINT,
    "source" VARCHAR,
    tracks BIGINT,
    lengths BIGINT[]
);
```

## `musicbrainz.duckdb`, the tables used here

```sql
CREATE TABLE "release"(
    id BIGINT,
    gid VARCHAR,
    "name" VARCHAR,
    artist VARCHAR,
    "year" BIGINT,
    "comment" VARCHAR,
    plain VARCHAR
);
CREATE TABLE track(
    release_id BIGINT,
    disc BIGINT,
    "position" BIGINT,
    "name" VARCHAR,
    recording_id BIGINT,
    ms BIGINT
);
CREATE TABLE disc(
    offsets VARCHAR,
    leadout BIGINT,
    release_id BIGINT,
    disc BIGINT
);
```

# The AI steps *(proposed)*

1. **exact, high**: accept.
2. **medium, low: a cheap agent.** It sees our tags beside the candidate's track list, and the other candidates. It answers yes, no, or another
   of them. It has no tools.
3. **ai, and every no: a better agent.** It searches MusicBrainz in SQL.
4. **Not in MusicBrainz: the files' own tags.** Home recordings end here.

Then a second step adds works, people and dates to each release.

Each agent would be a row, so that cost and progress are queries too:

```sql
CREATE TABLE agent_thread (
    id BIGINT PRIMARY KEY,
    unit VARCHAR NOT NULL,          -- unit.unit
    kind VARCHAR NOT NULL,          -- 'check' or 'search'
    model VARCHAR NOT NULL,
    status VARCHAR NOT NULL,        -- 'queued', 'running', 'done' or 'failed'
    started_at TIMESTAMP,
    finished_at TIMESTAMP,
    input_tokens BIGINT,
    cached_tokens BIGINT,
    output_tokens BIGINT,
    verdict VARCHAR,                -- 'yes', 'no', 'other' or 'not in MusicBrainz'
    release_id BIGINT,              -- what it chose
    reason VARCHAR
);
```

# Still open

- Should one doubtful CD hold up its whole release? It does now.
- Does the exact edition matter? Lengths can't settle it.
- Should CDs of 1 or 2 tracks go by title and artist instead of to an agent?
- Should 3 known tracks ever be medium? On CVG, 4 of the 6 medium discs with 3 or 4 known tracks were wrong.
- Files without an id could also be grouped by when they were added, across albums. That would help where album names are works.
- Keep the second-best *different* album and its error: a wide gap is evidence too.
