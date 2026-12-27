-- Finds which recording and which release each file is, by rules alone. See mechanical.py, which runs this.
--
-- It reads files (scan_media.py), it (itunes.duckdb) and mb (musicbrainz.duckdb), and leaves one row per file in found.
-- The rules go from the best to the weakest, and a file keeps the first that names it.

CREATE OR REPLACE MACRO plain(s) AS trim(regexp_replace(strip_accents(lower(coalesce(s, ''))), '[^\p{L}\p{N}]+', ' ', 'g'));
CREATE OR REPLACE MACRO words(s) AS list_distinct(list_filter(string_split(plain(s), ' '), lambda w: len(w) > 2));
-- How much of the shorter of two texts is in the other
CREATE OR REPLACE MACRO alike(a, b) AS len(list_intersect(words(a), words(b))) / greatest(1, least(len(words(a)), len(words(b))));

CREATE OR REPLACE TABLE song AS
SELECT row_number() OVER (ORDER BY f.path) AS id, f.*, s.name AS title, s.artist, s.album_artist, s.composer, s.album, s.genre, s.year, s.grouping, s.comments,
    regexp_replace(f.path, '/[^/]*$', '') AS folder
FROM files f LEFT JOIN (SELECT *, lower(nfc_normalize(url_decode(split_part(location, '/AJGiTunes/', 2)))) AS at FROM it.song) s ON s.at = lower(f.path)
QUALIFY row_number() OVER (PARTITION BY f.path ORDER BY s.id) = 1;

-- Which files came from one CD. The table of contents and Gracenote's id say so. Without either, a folder and a disc number stand in
CREATE OR REPLACE TABLE pile AS
SELECT dense_rank() OVER (ORDER BY key) AS pile, id, key[1] AS by, tracks, sectors, exact, title
FROM (SELECT *, CASE WHEN toc IS NOT NULL THEN ['toc', toc::VARCHAR] WHEN cd IS NOT NULL THEN ['cd', cd] WHEN cddb IS NOT NULL THEN ['half', folder || coalesce(disc, 1) || cddb]
        ELSE ['folder', folder || coalesce(disc, 1)] END AS key, cd_tracks AS tracks FROM song WHERE sectors > 0);

-- Every track of every CD that MusicBrainz has the table of contents of
CREATE OR REPLACE TABLE cut AS
SELECT release_id, disc, layout, n, i AS position, coalesce(o[i + 1], leadout) - o[i] AS sectors
FROM (SELECT release_id, disc, leadout, o, len(o) AS n, row_number() OVER () AS layout, unnest(range(1, len(o) + 1)) AS i
    FROM (SELECT DISTINCT release_id, disc, leadout, ('[' || trim(offsets, '{}') || ']')::BIGINT[] AS o FROM mb.disc))
WHERE n IN (SELECT tracks FROM pile) OR n >= 3;

-- A layout fits a pile if it has a track of the length of each file. Two files can't be one track, unless one is a copy
CREATE OR REPLACE TABLE fit AS
WITH big AS (SELECT pile, count(*) AS files, any_value(tracks) AS tracks, count(DISTINCT sectors) AS lengths FROM pile GROUP BY 1 HAVING count(*) >= 3),
near AS (SELECT p.pile, c.layout, p.id, c.position, abs(p.sectors - c.sectors) AS off, b.files, b.tracks, c.n, c.release_id, c.disc
    FROM big b JOIN pile p USING (pile) JOIN (SELECT unnest([-3, -2, -1, 0, 1, 2, 3]) AS d) ON d = 0 OR NOT exact OR abs(d) <= 2
    JOIN cut c ON c.sectors = p.sectors + d AND (b.tracks IS NULL OR c.n = b.tracks) AND c.n >= b.files * 0.8),
fits AS (SELECT pile, layout, release_id, disc, n, any_value(files) AS files, any_value(tracks) AS tracks, count(DISTINCT id) AS hits, count(DISTINCT position) AS places, count(DISTINCT id) FILTER (off = 0) AS spot_on
    FROM near GROUP BY ALL)
SELECT *, CASE WHEN hits = files AND places >= n THEN 'whole CD' WHEN hits = files THEN 'part of a CD' ELSE 'most of a CD' END AS how
FROM fits WHERE places >= hits * 0.9 AND ((hits = files AND (places = n OR hits >= 4)) OR (hits >= 6 AND hits >= 0.75 * files));

-- One layout for each pile, and the releases that have it. Among editions, the one whose name is most like the album's, then the one with the
-- most said about it, then the oldest
CREATE OR REPLACE TABLE said AS SELECT release_id, count(*) AS n FROM mb.track JOIN mb.recording_work USING (recording_id) WHERE release_id IN (SELECT release_id FROM fit) GROUP BY 1;
CREATE OR REPLACE TABLE disc_of AS
WITH label AS (SELECT pile, string_agg(DISTINCT concat_ws(' ', s.album, s.artist, s.composer), ' ') AS label, mode(year) AS year FROM pile p JOIN song s USING (id) GROUP BY 1)
SELECT f.pile, f.how, f.release_id, f.disc, f.layout, count(*) OVER (PARTITION BY f.pile) AS editions, f.spot_on, f.hits
FROM fit f JOIN label l USING (pile) JOIN mb.release r ON r.id = f.release_id LEFT JOIN said USING (release_id)
QUALIFY row_number() OVER (PARTITION BY f.pile ORDER BY f.hits DESC, f.spot_on >= 0.9 * f.hits DESC, coalesce(said.n, 0) >= 0.5 * f.n DESC, round(alike(r.name || ' ' || r.artist, l.label), 1) DESC, f.spot_on DESC, r.year NULLS LAST, r.id) = 1;

-- Which track each file is. The nearest in length, and then the one that has the more likely title
CREATE OR REPLACE TABLE placed AS
SELECT id, how, release_id, disc, position, off, editions FROM (
    SELECT p.id, d.how, d.release_id, d.disc, c.position, abs(p.sectors - c.sectors) AS off, d.editions, alike(p.title, t.name) AS same, s.track = c.position AS same_place
    FROM disc_of d JOIN pile p USING (pile) JOIN cut c ON c.layout = d.layout AND abs(c.sectors - p.sectors) <= 3 JOIN song s USING (id)
    LEFT JOIN mb.track t ON t.release_id = d.release_id AND t.disc = d.disc AND t.position = c.position)
QUALIFY row_number() OVER (PARTITION BY id ORDER BY off, same DESC, same_place DESC NULLS LAST, position) = 1;

-- What is left, by folder: a whole CD whose every track is somewhere in it, though other music is too
CREATE OR REPLACE TABLE mixed AS
WITH rest AS (SELECT folder, id, sectors, exact FROM song WHERE sectors > 0 AND id NOT IN (SELECT id FROM placed)),
near AS (SELECT r.folder, c.layout, c.release_id, c.disc, c.n, r.id, c.position, abs(r.sectors - c.sectors) AS off FROM rest r JOIN (SELECT unnest([-3, -2, -1, 0, 1, 2, 3]) AS d) ON d = 0 OR NOT exact
    JOIN cut c ON c.sectors = r.sectors + d WHERE c.n >= 4),
whole AS (SELECT folder, layout, release_id, disc, n FROM near GROUP BY ALL HAVING count(DISTINCT position) = n AND count(DISTINCT id) >= n)
SELECT id, folder, release_id, disc, position, off, n FROM near JOIN whole USING (folder, layout, release_id, disc, n)
QUALIFY row_number() OVER (PARTITION BY id ORDER BY n DESC, release_id, off) = 1;

-- A CD that MusicBrainz knows only the times of its tracks for, to the second or so: every track has to agree, and the names have to be alike
CREATE OR REPLACE TABLE timed AS
WITH rest AS (SELECT p.*, s.ms, s.album, s.artist, s.composer, s.track FROM pile p JOIN song s USING (id) WHERE id NOT IN (SELECT id FROM placed UNION SELECT id FROM mixed)),
ours AS (SELECT pile, count(*) AS n, sum(ms) AS total, list(ms ORDER BY ms) AS lengths, string_agg(DISTINCT concat_ws(' ', album, artist, composer), ' ') AS label, string_agg(title, ' ') AS titles
    FROM rest GROUP BY 1 HAVING count(*) >= 4 AND count(*) = coalesce(any_value(tracks), count(*))),
theirs AS (SELECT release_id, disc, count(*) AS n, sum(ms) AS total, list(ms ORDER BY ms) AS lengths, string_agg(name, ' ') AS titles FROM mb.track GROUP BY 1, 2
    HAVING count(ms) = count(*) AND count(*) IN (SELECT n FROM ours)),
fits AS (SELECT o.pile, t.release_id, t.disc, list_max(list_transform(list_zip(o.lengths, t.lengths), lambda x: abs(x[1] - x[2]))) AS off,
        alike(r.name || ' ' || r.artist, o.label) AS named, alike(t.titles, o.titles) AS titled
    FROM ours o JOIN theirs t ON t.n = o.n AND abs(t.total - o.total) <= 1500 * o.n JOIN mb.release r ON r.id = t.release_id
    WHERE list_max(list_transform(list_zip(o.lengths, t.lengths), lambda x: abs(x[1] - x[2]))) <= 2500 QUALIFY row_number() OVER (PARTITION BY pile ORDER BY named + titled DESC, off) = 1)
SELECT r.id, f.release_id, f.disc, t.position, f.off, f.named, f.titled FROM fits f JOIN rest r USING (pile) JOIN mb.track t ON t.release_id = f.release_id AND t.disc = f.disc AND abs(t.ms - r.ms) <= 2500
WHERE named + titled >= 0.5 QUALIFY row_number() OVER (PARTITION BY r.id ORDER BY round(alike(r.title, t.name), 1) DESC, abs(t.ms - r.ms), t.position) = 1;

-- The industry's code for a recording, which files from the iTunes Store have
CREATE OR REPLACE TABLE coded AS
SELECT s.id, x.recording_id FROM song s JOIN mb.isrc x ON x.isrc = s.isrc JOIN mb.recording r ON r.id = x.recording_id
QUALIFY row_number() OVER (PARTITION BY s.id ORDER BY abs(r.ms - s.ms) NULLS LAST, r.id) = 1;

-- The same title, somebody in common, and a length within three seconds
CREATE OR REPLACE TABLE titled AS
WITH rest AS (SELECT * , plain(regexp_replace(title, '\s*[(\[][^)\]]*(remaster|version|bonus|feat)[^)\]]*[)\]]', '', 'gi')) AS key FROM song
    WHERE id NOT IN (SELECT id FROM placed UNION SELECT id FROM mixed UNION SELECT id FROM timed UNION SELECT id FROM coded))
SELECT s.id, r.id AS recording_id, abs(r.ms - s.ms) AS off FROM rest s JOIN mb.recording r ON r.plain = s.key AND len(s.key) > 3 AND abs(r.ms - s.ms) <= 3000
WHERE alike(r.artist, concat_ws(' ', s.artist, s.album_artist, s.composer)) >= 0.5
QUALIFY row_number() OVER (PARTITION BY s.id ORDER BY (SELECT count(*) FROM mb.recording_work w WHERE w.recording_id = r.id) > 0 DESC, abs(r.ms - s.ms) // 1000, r.id) = 1;

CREATE OR REPLACE TABLE found AS
WITH by_disc AS (SELECT id, how, release_id, disc, position, off, editions FROM placed
    UNION ALL SELECT id, 'CD mixed with others', release_id, disc, position, off, NULL FROM mixed
    UNION ALL SELECT id, 'track times only', release_id, disc, position, off, NULL FROM timed)
SELECT s.id, coalesce(d.how, CASE WHEN c.id IS NOT NULL THEN 'ISRC' WHEN t.id IS NOT NULL THEN 'title, artist and length' ELSE 'nothing' END) AS how,
    d.release_id, d.disc, d.position, d.editions, coalesce(k.recording_id, c.recording_id, t.recording_id) AS recording_id
FROM song s LEFT JOIN by_disc d USING (id) LEFT JOIN mb.track k ON k.release_id = d.release_id AND k.disc = d.disc AND k.position = d.position
LEFT JOIN coded c ON c.id = s.id LEFT JOIN titled t ON t.id = s.id
QUALIFY row_number() OVER (PARTITION BY s.id ORDER BY k.recording_id) = 1;
