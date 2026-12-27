-- Finds which MusicBrainz release each CD is, by nothing but the lengths of its tracks. See match.py, which runs this.
--
-- It reads mb (musicbrainz.duckdb), fp (fingerprint.sql), it (itunes.duckdb) and the file $files (scan_media.py), and leaves all
-- its work in the database it runs in. Lengths are in samples, 44,100 to the second. A CD is cut into sectors of 588.

-- step: read files
CREATE TYPE confidence AS ENUM ('exact', 'high', 'medium', 'low', 'ai');
CREATE TABLE file AS
SELECT row_number() OVER (ORDER BY f.path) AS id, f.*, regexp_replace(f.path, '/[^/]*$', '') AS folder,
    s.name AS title, s.artist, s.album_artist, s.composer, s.album, s.genre, s.year, s.track_count, s.date_added
FROM read_parquet(getvariable('files')) f
LEFT JOIN (SELECT *, lower(nfc_normalize(url_decode(split_part(location, '/' || getvariable('library') || '/', 2)))) AS loc FROM it.song) s ON s.loc = lower(f.path)
QUALIFY row_number() OVER (PARTITION BY f.path ORDER BY s.id) = 1;

-- step: group into discs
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

-- step: fingerprint our discs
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

-- step: compare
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

-- step: compare what is left, cut differently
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

-- step: choose the edition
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

-- step: roll up into releases, and queue for agents
-- A release is what gets tagged. What wasn't found goes by its folder and album. One doubtful CD makes the release doubtful
CREATE TABLE file_match AS
SELECT f.id AS file_id, d.disc_id, coalesce(d.grouped_by, 'none') AS grouped_by, coalesce(m.confidence, 'ai'::confidence) AS confidence, m.release_id, m.medium, m.rms, m.names,
    coalesce(m.gid, concat_ws(' | ', f.folder, f.album)) AS unit
FROM file f LEFT JOIN disc_file d ON d.file_id = f.id LEFT JOIN match m USING (disc_id);
CREATE TABLE unit AS
SELECT unit, any_value(release_id) AS release_id, count(*) AS files, count(DISTINCT disc_id) AS discs, max(confidence) AS confidence,
    CASE max(confidence) WHEN 'exact' THEN 'accept' WHEN 'high' THEN 'accept' WHEN 'ai' THEN 'expensive agent' ELSE 'cheap agent' END AS lane
FROM file_match GROUP BY 1;
