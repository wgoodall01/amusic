-- Which songs an agent gets, and in what order. describe.py runs this on the MusicBrainz database, with the songs in the table `given`:
-- n (their order), song, name, album, path and composer.
--
-- A composer with more songs than fit in one batch gets a chain of agents, each going on where the last one stopped. Everything else is
-- packed into batches that have nothing to do with each other. Albums stay whole, and those that are hard to describe go first, or together.

CREATE TEMP MACRO no_disc(s) AS regexp_replace(coalesce(s, ''), '\s*[(\[]?\b(dis[ck]|cd)[ _]*\d+\b[)\]]?\s*$', '', 'i');     -- the discs of a set go together
CREATE TEMP MACRO last_name(s) AS coalesce(split_part(amusic.plain(regexp_replace(s, '^(\pL+), .*', '\1')), ' ', -1), '');    -- also of "Strauss, Richard"
-- "Symphony No.10 (Rattle, BPO) - I. Adagio" is a "symphony no 10"
CREATE TEMP MACRO piece(s) AS amusic.plain(regexp_replace(regexp_replace(s, '\s*[(\[].*?[)\]]', '', 'g'),
    '( - |:|, (op|act|scene|prologue|opera|part|bwv|bmv|d|k|[ivx]+)\b| in [a-g][ -]).*$', '', 'i'));

CREATE TEMP TABLE asked AS SELECT *, piece(name) AS piece, last_name(composer) AS last, no_disc(album) AS title, no_disc(regexp_replace(path, '/[^/]*$', '')) AS folder FROM given;

-- Whole works by these composers, under all their names
CREATE TEMP TABLE theirs AS
WITH called AS (SELECT split_part(plain, ' ', -1) AS last, id FROM artist UNION SELECT split_part(plain, ' ', -1), artist_id FROM artist_alias),
    wrote AS (SELECT DISTINCT last, work_id FROM work_credit JOIN called ON id = artist_id WHERE last IN (SELECT last FROM asked WHERE last <> ''))
SELECT last, w.id, w.comment, t.plain FROM wrote JOIN work w ON w.id = work_id
JOIN (SELECT id AS work_id, plain FROM work UNION SELECT work_id, plain FROM work_alias) t USING (work_id)
WHERE NOT EXISTS (SELECT 1 FROM work_link l WHERE l.other_id = w.id AND l.relation = 'parts');

-- What takes judgement: which of several versions this is, and who wrote what of an arrangement
CREATE TEMP TABLE judged AS
WITH versions AS (
    SELECT piece, last, count(DISTINCT id) AS n FROM (SELECT DISTINCT piece, last FROM asked WHERE last <> '' AND length(piece) > 3) p JOIN theirs t USING (last)
    WHERE (t.plain = piece OR starts_with(t.plain, piece || ' ')) AND regexp_matches(comment, 'version|compl|\bed\.|edition|reconstr|revis', 'i') GROUP BY ALL)
SELECT a.*, coalesce(v.n, 0) > 1 OR last <> '' AND regexp_matches(concat_ws(' | ', name, composer), '\pL/\pL|\barr\b|arrang|transcri|orchestrat|paraphras|complet(ed|ion) by|\bed\.', 'i') AS hard
FROM asked a LEFT JOIN versions v USING (piece, last);

CREATE TEMP TABLE album AS
WITH albums AS (SELECT title, folder, count(*) AS songs, min(n) AS first, mode(last ORDER BY n) AS who, avg(hard::INT) AS share FROM judged GROUP BY ALL),
    sized AS (SELECT *, share > 0.1 AS hard, who <> '' AND sum(songs) OVER (PARTITION BY who) > $most AS chained FROM albums)
-- A chain starts with what is hardest, then has the big albums. The rest is by composer
SELECT *, row_number() OVER (ORDER BY chained DESC, CASE WHEN chained THEN who END, NOT hard, CASE WHEN chained THEN share END DESC, CASE WHEN chained THEN songs END DESC, who, title, first) AS i FROM sized;

CREATE TEMP TABLE planned AS
WITH RECURSIVE packed AS (
    SELECT *, 1 AS batch, songs AS filled FROM album WHERE i = 1
    UNION ALL
    SELECT a.*, p.batch + fresh::INT, CASE WHEN fresh THEN a.songs ELSE p.filled + a.songs END
    FROM packed p JOIN album a ON a.i = p.i + 1,
        LATERAL (SELECT CASE WHEN a.chained AND p.chained THEN a.who <> p.who ELSE a.chained <> p.chained OR a.hard <> p.hard OR p.filled + a.songs > $most END AS fresh))
SELECT j.n, p.batch, p.who, p.chained, p.hard FROM judged j JOIN packed p USING (title, folder) ORDER BY p.i, j.n;
