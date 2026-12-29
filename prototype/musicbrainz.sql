-- What we add to the MusicBrainz dump, in a schema of our own. METADATA_GUIDE.md says how to use the views.
-- `uv run prototype/musicbrainz.py views data/musicbrainz.duckdb` makes all of it again.

CREATE SCHEMA IF NOT EXISTS amusic;

-- A name without case, accents or punctuation, to search by
CREATE OR REPLACE MACRO amusic.plain(s) AS trim(regexp_replace(lower(strip_accents(s)), '[^\p{L}\p{N}]+', ' ', 'g'));
CREATE OR REPLACE MACRO amusic.years(a, b) AS CASE WHEN a = b OR b IS NULL THEN a::VARCHAR WHEN a IS NULL THEN b::VARCHAR ELSE a || '-' || b END;
CREATE OR REPLACE MACRO amusic.listed(names, n) AS
    nullif(array_to_string(list_sort(list_distinct(names))[:n], ', ') || CASE WHEN len(list_distinct(names)) > n THEN ', ...' ELSE '' END, '');
-- A name in another alphabet, with the one that it has in ours
CREATE OR REPLACE MACRO amusic.latin(name, sort_name) AS
    CASE WHEN regexp_matches(name, '\p{Latin}') OR NOT regexp_matches(sort_name, '\p{Latin}') THEN name ELSE name || ' [' || sort_name || ']' END;
-- Is it somebody that you hear?
CREATE OR REPLACE MACRO amusic.performs(role) AS role NOT IN ('producer', 'sound', 'balance', 'engineer', 'mix', 'mastering', 'recording', 'editor', 'audio',
    'programming', 'art direction', 'photography', 'design/illustration', 'liner notes', 'misc', 'phonographic copyright', 'copyright', 'design', 'graphic design',
    'booklet editor', 'publishing');

-- What a work is found by: all its titles, and all the names of whoever wrote it
CREATE OR REPLACE TABLE amusic.work_text AS
WITH titles AS (SELECT work_id, string_agg(DISTINCT plain, ' | ') AS others FROM work_alias GROUP BY 1),
    called AS (SELECT id AS artist_id, plain FROM artist UNION SELECT id, amusic.plain(sort_name) FROM artist UNION SELECT artist_id, plain FROM artist_alias),
    names AS (SELECT artist_id, string_agg(plain, ' | ') AS names FROM called WHERE artist_id IN (SELECT artist_id FROM work_credit) GROUP BY 1),
    people AS (SELECT work_id, string_agg(names, ' | ') AS people FROM (SELECT DISTINCT work_id, artist_id FROM work_credit) JOIN names USING (artist_id) GROUP BY 1)
SELECT w.id, concat_ws(' | ', w.plain, t.others) AS find, p.people AS find_people
FROM work w LEFT JOIN titles t ON t.work_id = w.id LEFT JOIN people p ON p.work_id = w.id;

-- Every part of every work, however deep. place puts them in order: [2, 1] is the first part of the second part
CREATE OR REPLACE TABLE amusic.work_part AS
WITH RECURSIVE step AS (SELECT work_id, other_id, row_number() OVER (PARTITION BY work_id ORDER BY position, other_id) AS n
        FROM (SELECT work_id, other_id, min(position) AS position FROM work_link WHERE relation = 'parts' GROUP BY 1, 2)),
    down AS (SELECT work_id AS whole, other_id AS part, [n] AS place, [work_id, other_id] AS seen FROM step
        UNION ALL SELECT d.whole, s.other_id, list_append(d.place, s.n), list_append(d.seen, s.other_id)
        FROM down d JOIN step s ON s.work_id = d.part WHERE len(d.place) < 8 AND NOT list_contains(d.seen, s.other_id))
SELECT whole, part, place FROM down ORDER BY whole, place;

-- Who performs a recording, when, and what it plays. There are tens of millions, so they are put together here, in order of id, where one is quick to find
CREATE OR REPLACE TABLE amusic.recording_text AS
WITH credit AS (SELECT recording_id, amusic.listed(list(artist || ' [' || coalesce(detail, role) || ']'), 20) AS performers, min(coalesce(begin_year, end_year)) AS a, max(coalesce(end_year, begin_year)) AS b
        FROM recording_credit WHERE amusic.performs(role) GROUP BY 1),
    played AS (SELECT recording_id, amusic.listed(list(w.name || ' (mb ' || w.id || ')' || coalesce(' [' || x.detail || ']', '')), 4) AS works, min(coalesce(begin_year, end_year)) AS a, max(coalesce(end_year, begin_year)) AS b
        FROM recording_work x JOIN work w ON w.id = x.work_id GROUP BY 1)
SELECT recording_id AS id, amusic.years(least(c.a, p.a), greatest(c.b, p.b)) AS recorded, performers, works FROM credit c FULL JOIN played p USING (recording_id) ORDER BY 1;

-- The same for a release: who is credited on it, or on any of its tracks
CREATE OR REPLACE TABLE amusic.release_text AS
WITH size AS (SELECT release_id, count(*) AS tracks FROM track GROUP BY 1),
    credit AS (SELECT release_id, artist || ' [' || coalesce(detail, role) || ']' AS who, begin_year, end_year FROM release_credit WHERE amusic.performs(role)
        UNION ALL SELECT DISTINCT t.release_id, c.artist || ' [' || coalesce(c.detail, c.role) || ']', c.begin_year, c.end_year
            FROM track t JOIN recording_credit c ON c.recording_id = t.recording_id WHERE amusic.performs(c.role)),
    credits AS (SELECT release_id, amusic.listed(list(who), 40) AS performers, amusic.years(min(coalesce(begin_year, end_year)), max(coalesce(end_year, begin_year))) AS recorded FROM credit GROUP BY 1)
SELECT release_id AS id, tracks, recorded, performers FROM size LEFT JOIN credits USING (release_id) ORDER BY 1;

-- A subquery in a view only runs for the rows that are asked for. So searching is quick by what is in a table (find, title, mb), and slow by what is put together here.

CREATE OR REPLACE VIEW amusic.works_v AS
SELECT w.id AS mb, w.name AS title, w.comment, w.kind, w.key,
    (SELECT amusic.listed(list(amusic.latin(a.name, a.sort_name)), 8) FROM work_credit c JOIN artist a ON a.id = c.artist_id
        WHERE c.work_id = w.id AND c.role = 'composer') AS composers,
    (SELECT amusic.years(min(coalesce(begin_year, end_year)), max(coalesce(end_year, begin_year))) FROM work_credit c WHERE c.work_id = w.id AND c.role = 'composer') AS composed,
    (SELECT amusic.listed(list(amusic.latin(a.name, a.sort_name)), 8) FROM work_credit c JOIN artist a ON a.id = c.artist_id
        WHERE c.work_id = w.id AND c.role = 'librettist') AS librettists,
    (SELECT amusic.listed(list(c.role || ': ' || amusic.latin(a.name, a.sort_name) || coalesce(' (' || amusic.years(c.begin_year, c.end_year) || ')', '')), 8)
        FROM work_credit c JOIN artist a ON a.id = c.artist_id WHERE c.work_id = w.id AND c.role NOT IN ('composer', 'librettist', 'publishing', 'dedication', 'misc')) AS others,
    (SELECT amusic.listed(list(p.name || ' (mb ' || p.id || ')'), 3) FROM work_link l JOIN work p ON p.id = l.work_id WHERE l.other_id = w.id AND l.relation = 'parts') AS part_of,
    (SELECT min(r.first_released) FROM recording_work x JOIN recording r ON r.id = x.recording_id WHERE x.work_id = w.id) AS first_release,
    (SELECT count(*) FROM recording_work x WHERE x.work_id = w.id) AS recordings,
    t.find, t.find_people
FROM work w JOIN amusic.work_text t ON t.id = w.id;

CREATE OR REPLACE VIEW amusic.work_parts_v AS
SELECT p.whole AS whole_mb, a.name AS whole, p.place, len(p.place) AS depth, p.part AS mb, b.name AS title, b.key
FROM amusic.work_part p JOIN work a ON a.id = p.whole JOIN work b ON b.id = p.part;

-- Reads from left to right: title, relation, original. The composer of a part is often only given on the whole
CREATE OR REPLACE VIEW amusic.work_links_v AS
SELECT d.id AS mb, d.name AS title, d.comment,
    CASE l.relation WHEN 'arrangement' THEN 'is an arrangement of' WHEN 'orchestration' THEN 'is an orchestration of' WHEN 'based on' THEN 'is based on'
        WHEN 'other version' THEN 'is another version of' WHEN 'revision of' THEN 'is a revision of' ELSE 'is an adaptation of' END AS relation,
    o.id AS original_mb, o.name AS original, o.comment AS original_comment,
    (SELECT amusic.listed(list(name), 8) FROM (
        SELECT amusic.latin(a.name, a.sort_name) AS name FROM (SELECT o.id AS id, 0 AS up UNION ALL SELECT p.whole, len(p.place) FROM amusic.work_part p WHERE p.part = o.id) s
        JOIN work_credit c ON c.work_id = s.id AND c.role = 'composer' JOIN artist a ON a.id = c.artist_id QUALIFY rank() OVER (ORDER BY s.up) = 1)) AS original_composers,
    t.find, t.find_people, u.find AS find_original
FROM work_link l JOIN work d ON d.id = l.other_id JOIN work o ON o.id = l.work_id JOIN amusic.work_text t ON t.id = d.id JOIN amusic.work_text u ON u.id = o.id
WHERE l.relation IN ('arrangement', 'orchestration', 'based on', 'other version', 'revision of', 'adaptation');

CREATE OR REPLACE VIEW amusic.recordings_v AS
SELECT r.id AS recording, r.name AS title, r.artist, r.comment, r.ms // 1000 AS seconds, r.first_released AS first_release, t.recorded, t.performers, t.works, r.plain AS find
FROM recording r LEFT JOIN amusic.recording_text t ON t.id = r.id;

CREATE OR REPLACE VIEW amusic.release_tracks_v AS
SELECT t.release_id AS release_mb, t.disc, t.position, t.name AS title, t.ms // 1000 AS seconds, x.recorded, x.performers, x.works, t.recording_id AS recording
FROM track t LEFT JOIN amusic.recording_text x ON x.id = t.recording_id;

CREATE OR REPLACE VIEW amusic.releases_v AS
SELECT r.id AS mb, r.name AS title, r.artist, r.year, r.comment, t.tracks, t.recorded, t.performers, r.plain AS find
FROM release r LEFT JOIN amusic.release_text t ON t.id = r.id;
