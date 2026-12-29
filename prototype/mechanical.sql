-- Makes a library of what identify.sql found: works with their parts, albums with their tracks, and who wrote and played them.
-- It leaves node (one row for each work and rec), play, and fact (one row for each tagging). See mechanical.py, which runs this.

CREATE OR REPLACE MACRO clean(s) AS trim(regexp_replace(replace(replace(s, '‐', '-'), '′', '’'), '\s+', ' ', 'g'));
CREATE OR REPLACE MACRO big(kind) AS coalesce(kind, '') IN ('Symphony', 'Opera', 'Operetta', 'Musical', 'Zarzuela', 'Concerto', 'Sonata', 'Quartet', 'Cantata', 'Mass', 'Oratorio', 'Ballet', 'Suite', 'Partita',
    'Song-cycle', 'Symphonic poem', 'Incidental music', 'Soundtrack', 'Overture');
CREATE OR REPLACE MACRO name_of(name, sort_name) AS CASE WHEN regexp_matches(name, '\p{Latin}') OR NOT regexp_matches(sort_name, '\p{Latin}') THEN name
    ELSE trim(concat_ws(' ', split_part(sort_name, ', ', 2), split_part(sort_name, ', ', 1))) END;

-- Tracks. Those with an id below 0 are missing: we have the rest of their CD
CREATE OR REPLACE TABLE item AS
WITH gone AS (SELECT DISTINCT t.release_id, t.disc, t.position, t.recording_id FROM (SELECT DISTINCT release_id, disc FROM found WHERE how IN ('part of a CD', 'most of a CD')) d JOIN mb.track t USING (release_id, disc)
    WHERE NOT EXISTS (FROM found f WHERE f.release_id = t.release_id AND f.disc = t.disc AND f.position = t.position) AND t.recording_id NOT IN (SELECT recording_id FROM found WHERE recording_id IS NOT NULL)),
-- A file that was found by itself goes to a release with the same name as its album, if there is one
near AS (SELECT f.id, t.release_id, t.disc, t.position, r.year, count(*) OVER (PARTITION BY s.folder, t.release_id) AS friends FROM found f JOIN song s USING (id) JOIN mb.track t ON t.recording_id = f.recording_id JOIN mb.release r ON r.id = t.release_id
    WHERE f.release_id IS NULL AND alike(r.name, s.album) >= 0.7 AND abs(len(words(r.name)) - len(words(s.album))) <= 2),
alone AS (FROM near QUALIFY row_number() OVER (PARTITION BY id ORDER BY friends DESC, year NULLS LAST, release_id, disc, position) = 1)
SELECT f.id, f.how, coalesce(f.release_id, a.release_id) AS release_id, coalesce(f.disc, a.disc) AS disc, coalesce(f.position, a.position) AS position, f.recording_id FROM found f LEFT JOIN alone a USING (id)
UNION ALL SELECT -row_number() OVER (ORDER BY release_id, disc, position), 'missing', release_id, disc, position, recording_id FROM gone;

-- What each track plays. If nobody told MusicBrainz, another edition of the same CD may know, or a work has just that name and is by the same composer
CREATE OR REPLACE TABLE plays AS
WITH straight AS (SELECT id, work_id, any_value(detail) AS detail, min(coalesce(begin_year, end_year)) AS year FROM item JOIN mb.recording_work USING (recording_id) GROUP BY 1, 2),
cousin AS (SELECT i.id, w.work_id, any_value(w.detail) AS detail, NULL::BIGINT AS year FROM item i JOIN pile p USING (id) JOIN fit f ON f.pile = p.pile JOIN mb.track t ON t.release_id = f.release_id AND t.disc = f.disc AND t.position = i.position
    JOIN mb.track own ON own.release_id = i.release_id AND own.disc = i.disc AND own.position = i.position JOIN mb.recording_work w ON w.recording_id = t.recording_id
    WHERE i.id NOT IN (SELECT id FROM straight) AND abs(t.ms - own.ms) <= 3000 GROUP BY 1, 2),
silent AS (SELECT i.id, r.plain, concat_ws(' ', s.composer, l.artist, r.artist) AS people FROM item i JOIN mb.recording r ON r.id = i.recording_id LEFT JOIN song s ON s.id = i.id LEFT JOIN mb.release l ON l.id = i.release_id
    WHERE i.id NOT IN (SELECT id FROM straight UNION SELECT id FROM cousin) AND len(r.plain) > 3),
same_name AS MATERIALIZED (SELECT s.id, s.people, w.id AS work_id FROM silent s JOIN mb.work w ON w.plain = s.plain),
by_whom AS (SELECT n.id, n.work_id, n.people, n.work_id AS credited FROM same_name n UNION SELECT n.id, n.work_id, n.people, p.whole FROM same_name n JOIN mb.amusic.work_part p ON p.part = n.work_id),
right_one AS (SELECT DISTINCT b.id, b.work_id FROM by_whom b JOIN mb.work_credit c ON c.work_id = b.credited AND c.role IN ('composer', 'writer') AND alike(c.artist, b.people) > 0.6),
used AS (SELECT work_id, count(*) AS n FROM mb.recording_work WHERE work_id IN (SELECT work_id FROM right_one) GROUP BY 1),
named AS (SELECT id, work_id, NULL AS detail, NULL::BIGINT AS year FROM right_one LEFT JOIN used USING (work_id) QUALIFY row_number() OVER (PARTITION BY id ORDER BY n DESC NULLS LAST, work_id) = 1)
FROM straight UNION ALL FROM cousin UNION ALL FROM named;

-- For the rest the file's title is all there is: "Work - II. Movement", or "Work: Movement"
CREATE OR REPLACE TABLE own AS
WITH bare AS (SELECT i.id, s.path, s.track, s.disc, s.composer, coalesce(s.genre, '') AS genre, clean(coalesce(CASE WHEN i.id < 0 OR s.title IS NULL THEN t.name END, s.title, regexp_replace(regexp_replace(s.path, '^.*/', ''), '\.\w+$', ''))) AS title
    FROM item i LEFT JOIN song s USING (id) LEFT JOIN mb.track t ON t.release_id = i.release_id AND t.disc = i.disc AND t.position = i.position WHERE i.id NOT IN (SELECT id FROM plays)),
split AS (SELECT *, regexp_matches(genre, 'Classical|Opera') OR genre = '' AS art, 1 AS one FROM bare),
halves AS (SELECT *, regexp_extract(title, '^(.{4,}?)(?: - |: |,? [IVX]+\. )(.+)$', 1) AS a, regexp_extract(title, '^(.{4,}?)(?: - |: |,? [IVX]+\. )(.+)$', 2) AS b FROM split)
SELECT id, coalesce(composer, '') AS composer, art, trim(regexp_replace(regexp_replace(CASE WHEN art AND a <> '' THEN a ELSE title END, '\s*[(\[]([^)\]]*(remaster|version|live|bonus|feat)[^)\]]*|' || CASE WHEN art THEN '[^)\]]*' ELSE '§' END || ')[)\]]\s*$', '', 'gi'),
        CASE WHEN art THEN ',? \(?(Act )?[IVX]+\.[ivx]+\)?$' ELSE '§' END, '')) AS work,
    CASE WHEN art AND a <> '' THEN regexp_replace(b, '^([IVXLC]+[a-z]?|\d+)\. +', '') END AS part, CASE WHEN art AND a <> '' THEN coalesce(nullif(list_position(['I', 'II', 'III', 'IV', 'V', 'VI', 'VII', 'VIII', 'IX', 'X', 'XI', 'XII', 'XIII', 'XIV', 'XV', 'XVI', 'XVII', 'XVIII', 'XIX', 'XX'],
        coalesce(nullif(regexp_extract(b, '^([IVX]+)\. ', 1), ''), regexp_extract(title, ',? ([IVX]+)\. ', 1))), 0), try_cast(regexp_extract(b, '^(\d+)\. ', 1) AS BIGINT)) END AS part_no, path, track, disc FROM halves;

-- A work of the same composer that has the same numbers ("Op.55" and "op. 55", "BWV 148") and most of the words, or just the same name
CREATE OR REPLACE MACRO numbers(s) AS list_sort(list_distinct(regexp_extract_all(regexp_replace(lower(s), '\((1[4-9]|20)\d\d\)', '', 'g'), '\d+')));
-- The words that say which work it is. Its key is compared by itself
CREATE OR REPLACE MACRO key_of(s) AS regexp_extract(regexp_replace(regexp_replace(lower(s), '[‐– ]flat', '-flat', 'g'), '[‐– ]sharp', '-sharp', 'g'), '\b(?:in )([a-h](?:-flat|-sharp)?(?: major| minor|\b))', 1);
CREATE OR REPLACE MACRO gist(s) AS list_filter(words(s), lambda w: w NOT IN ('the', 'and', 'for', 'der', 'die', 'das', 'und', 'les', 'major', 'minor', 'flat', 'sharp', 'von', 'des', 'bwv'));
CREATE OR REPLACE MACRO shared(a, b) AS len(list_intersect(a, b)) / greatest(1, least(len(a), len(b)));
CREATE OR REPLACE TABLE guess AS
WITH who AS (SELECT DISTINCT composer, words(composer) AS w FROM own WHERE art AND len(words(composer)) > 0),
writer AS (SELECT artist_id, any_value(artist) AS artist, words(any_value(artist)) AS w, count(*) AS n FROM mb.work_credit WHERE role IN ('composer', 'writer') GROUP BY 1),
maker AS (SELECT h.composer, x.artist_id FROM (SELECT composer, w, unnest(w) AS one FROM who) h JOIN (SELECT *, unnest(w) AS one FROM writer) x USING (one) WHERE list_has_all(x.w, h.w)
    GROUP BY h.composer, x.artist_id, x.n QUALIFY row_number() OVER (PARTITION BY h.composer ORDER BY x.n DESC) <= 2),
theirs AS (SELECT DISTINCT m.composer, c.work_id FROM maker m JOIN mb.work_credit c ON c.artist_id = m.artist_id AND c.role IN ('composer', 'writer')),
called AS (SELECT t.composer, t.work_id, unnest([w.name]) AS name FROM theirs t JOIN mb.work w ON w.id = t.work_id UNION SELECT t.composer, t.work_id, a.name FROM theirs t JOIN mb.work_alias a ON a.work_id = t.work_id),
known AS (SELECT composer, work_id, name, plain(name) AS plain, plain(regexp_replace(name, ',? (op\.|WoO|BWV|HWV|RV|K\.|D\.|Hob|Sz\.|S\.|WAB|RT|FP|H\.|C\.) ?[\dIVX].*$', '')) AS bare, numbers(name) AS nums, gist(name) AS w, key_of(name) AS key FROM called),
sole AS (SELECT composer, bare FROM known WHERE len(bare) > 3 GROUP BY 1, 2 HAVING count(DISTINCT work_id) = 1),
ask AS (SELECT DISTINCT composer, work, plain(work) AS plain, numbers(work) AS nums, gist(work) AS w, key_of(work) AS key FROM own WHERE art AND work <> ''),
hit AS (SELECT a.composer, a.work, k.work_id, max(CASE WHEN k.plain = a.plain THEN 3 WHEN k.nums = a.nums THEN 2 ELSE 1 END + len(list_intersect(k.w, a.w)) / greatest(1, len(list_distinct(k.w || a.w)))) AS score
    FROM ask a JOIN known k ON k.composer = a.composer AND (k.plain = a.plain
        OR k.bare = a.plain AND EXISTS (FROM sole x WHERE x.composer = k.composer AND x.bare = k.bare)
        OR len(a.nums) > 0 AND len(k.nums) > 0 AND (list_has_all(k.nums, a.nums) AND len(k.nums) <= len(a.nums) + 1 OR list_has_all(a.nums, k.nums) AND len(a.nums) <= len(k.nums) + 1)
            AND len(list_intersect(k.w, a.w)) >= 0.6 * greatest(1, len(a.w)) AND (k.key = '' OR a.key = '' OR starts_with(k.key, a.key) OR starts_with(a.key, k.key)))
    GROUP BY 1, 2, 3),
heard_of AS (SELECT work_id, count(*) AS n FROM mb.recording_work WHERE work_id IN (SELECT work_id FROM hit) GROUP BY 1),
sized AS (SELECT whole AS work_id, count(*) AS n FROM mb.amusic.work_part WHERE whole IN (SELECT work_id FROM hit) GROUP BY 1),
inside AS (SELECT DISTINCT h.composer, h.work, h.work_id FROM hit h JOIN mb.amusic.work_part p ON p.part = h.work_id JOIN hit x ON x.work_id = p.whole AND x.composer = h.composer AND x.work = h.work AND x.score >= h.score - 0.6),
pick AS (SELECT h.composer, h.work, h.work_id FROM hit h ANTI JOIN inside i ON i.composer = h.composer AND i.work = h.work AND i.work_id = h.work_id LEFT JOIN sized z USING (work_id) LEFT JOIN heard_of o USING (work_id) LEFT JOIN mb.work w ON w.id = h.work_id
    QUALIFY row_number() OVER (PARTITION BY h.composer, h.work ORDER BY round(h.score, 1) - CASE WHEN w.comment LIKE '%catch-all%' THEN 1 ELSE 0 END DESC, coalesce(z.n, 0) > 0 DESC, o.n DESC NULLS LAST, h.work_id) = 1),
-- If that is a movement ("Partita no. 5: I. Praeambulum") and the file names another, it's the whole
best AS (SELECT p.composer, p.work, coalesce(max(CASE WHEN starts_with(w.name, x.name || ':') THEN x.id END), p.work_id) AS work_id FROM pick p JOIN mb.work w ON w.id = p.work_id LEFT JOIN mb.amusic.work_part u ON u.part = p.work_id LEFT JOIN mb.work x ON x.id = u.whole
    GROUP BY p.composer, p.work, p.work_id),
piece AS (SELECT o.id, b.work_id, p.part, len(p.place) = 1 AND p.place[1] = o.part_no AS same_place, shared(gist(o.part), gist(regexp_replace(w.name, '^.*?: ', ''))) AS same, numbers(o.part) AS a, numbers(regexp_replace(w.name, '^.*?: ', '')) AS b FROM own o JOIN best b USING (composer, work) JOIN mb.amusic.work_part p ON p.whole = b.work_id JOIN mb.work w ON w.id = p.part WHERE o.part IS NOT NULL),
right_piece AS (SELECT id, part FROM piece WHERE (len(a) = 0 OR len(b) = 0 OR list_has_all(a, b) OR list_has_all(b, a)) AND (same >= 0.6 OR same_place AND same >= 0.3) QUALIFY row_number() OVER (PARTITION BY id ORDER BY round(same, 1) + CASE WHEN same_place THEN 0.5 ELSE 0 END DESC, part) = 1)
SELECT o.id, b.work_id, CASE WHEN o.part IS NULL THEN b.work_id ELSE r.part END AS played FROM own o JOIN best b USING (composer, work) LEFT JOIN right_piece r USING (id) WHERE o.art;
INSERT INTO plays SELECT id, played, NULL, NULL FROM guess WHERE played IS NOT NULL;

-- The whole work that each belongs to: the largest that has a kind, such as an opera. A set, such as six quartets that were printed together, isn't
-- a work if what is in it is, and neither is a book of songs
CREATE OR REPLACE TABLE rooted AS
WITH used AS (SELECT work_id FROM plays UNION SELECT work_id FROM guess),
up AS (SELECT work_id, work_id AS root, 0 AS height FROM used UNION ALL SELECT u.work_id, p.whole, max(len(p.place)) FROM used u JOIN mb.amusic.work_part p ON p.part = u.work_id GROUP BY 1, 2),
many AS (SELECT root, count(*) AS played FROM up GROUP BY 1),
-- A song from a show belongs to it on a record of the show, and is a work of its own elsewhere
staged AS (SELECT DISTINCT root FROM (SELECT u.root, i.release_id FROM up u JOIN plays p USING (work_id) JOIN item i USING (id) WHERE u.height > 0 AND i.release_id IS NOT NULL GROUP BY 1, 2 HAVING count(DISTINCT work_id) >= 5))
SELECT u.work_id, u.root FROM up u JOIN many USING (root) JOIN mb.work r ON r.id = u.root JOIN mb.work w ON w.id = u.work_id
WHERE NOT (coalesce(w.kind, '') = 'Song' AND u.height > 0 AND (NOT big(r.kind) OR r.kind IN ('Musical', 'Soundtrack') AND u.root NOT IN (SELECT root FROM staged)))
QUALIFY row_number() OVER (PARTITION BY u.work_id ORDER BY big(r.kind) DESC, u.height DESC, played DESC, u.root) = 1;

-- Every work, and the parts that stand beside one that is played, so that it shows when some aren't
CREATE OR REPLACE TABLE tree AS
WITH place AS (SELECT whole AS root, part AS work_id, place FROM mb.amusic.work_part WHERE whole IN (SELECT root FROM rooted) QUALIFY row_number() OVER (PARTITION BY whole, part ORDER BY place) = 1),
played AS (SELECT r.root, p.place FROM rooted r JOIN place p USING (root, work_id)),
above AS (SELECT DISTINCT root, place[1:n] AS place FROM played, unnest(range(0, len(place))) AS t(n)),
crowd AS (SELECT p.root, p.place[1:len(p.place) - 1] AS place, count(*) AS n FROM place p GROUP BY 1, 2)
SELECT root, root AS work_id, []::BIGINT[] AS place FROM (SELECT DISTINCT root FROM rooted)
UNION ALL SELECT p.root, p.work_id, p.place FROM place p JOIN above a ON a.root = p.root AND a.place = p.place[1:len(p.place) - 1] JOIN crowd c ON c.root = a.root AND c.place = a.place
WHERE c.n <= 60 OR big((SELECT kind FROM mb.work WHERE id = p.root)) OR EXISTS (FROM played x WHERE x.root = p.root AND x.place[1:len(p.place)] = p.place);

CREATE OR REPLACE TABLE mb_work AS
SELECT 'w' || t.root || ':' || t.work_id AS node, t.root, t.work_id, t.place, 'w' || t.root || ':' || p.work_id AS parent, t.place[-1] AS position, w.name AS title, p_w.name AS parent_full, r.name AS root_full, w.kind, w.key, w.gid, w.comment
FROM tree t JOIN mb.work w ON w.id = t.work_id JOIN mb.work r ON r.id = t.root LEFT JOIN tree p ON p.root = t.root AND len(t.place) > 0 AND p.place = t.place[1:len(t.place) - 1] LEFT JOIN mb.work p_w ON p_w.id = p.work_id;

-- "Symphony no. 5 in C minor, op. 67" is a name, a key and an opus
CREATE OR REPLACE MACRO is_no(s) AS regexp_matches(s, '^(op\.|BWV|HWV|RV|KV?|D|Hob|WoO|WWV|TrV|L|S|Sz|BB|B|H|Z|FP|Wq|TWV|M|JB|AV|CD|P|SV|BuxWV|I/|JW|VB|W|T|SZ|DD|G|EG|Op\.)[. ]*[IVX\d]');
CREATE OR REPLACE TABLE titled_work AS
WITH bits AS (SELECT *, string_split(clean(title), ', ') AS bit, regexp_extract(clean(title), '^Kantate, (?:BWV [\dab]+) ?[„“"](.*?)[“”"]$', 1) AS cantata, regexp_extract(clean(title), '[„“"]([^“”"]+)[“”"]', 1) AS quoted,
    regexp_extract(clean(title), ' in ([A-H](?:-flat|-sharp)? (?:major|minor))\b', 1) AS in_key FROM mb_work WHERE len(place) = 0),
cut_up AS (SELECT *, list_filter(bit, lambda b, i: i = 1 OR NOT is_no(b)) AS kept, list_filter(bit, lambda b, i: i > 1 AND is_no(b)) AS numbers FROM bits)
SELECT node, CASE WHEN cantata <> '' THEN cantata ELSE trim(regexp_replace(regexp_replace(regexp_replace(CASE WHEN big(kind) AND quoted <> '' THEN regexp_replace(array_to_string(kept, ', '), ' ?[„“"][^“”"]+[“”"]', '') ELSE array_to_string(kept, ', ') END,
        ' in [A-H](-flat|-sharp)? (major|minor)\b', ''), '\bno\. ', 'No. ', 'g'), '\bnos\. ', 'Nos. ', 'g')) || CASE WHEN comment <> '' AND regexp_matches(comment, 'version|compl|edition|revis|arr|suite', 'i') AND comment NOT LIKE '%catch-all%' AND len(comment) < 60 THEN ' (' || comment || ')' ELSE '' END END AS name,
    CASE WHEN big(kind) AND cantata = '' THEN nullif(quoted, '') END AS nickname, coalesce(key, nullif(in_key, '')) AS key,
    list_transform(list_filter(numbers, lambda b: regexp_matches(b, '^op', 'i')), lambda b: regexp_replace(regexp_replace(regexp_replace(b, '^op\. ?', '', 'i'), ' no\. ?', '/'), ' .*$', '')) AS opus,
    list_transform(list_filter(numbers, lambda b: NOT regexp_matches(b, '^op', 'i')), lambda b: regexp_replace(b, ' ?[„“"].*$', '')) AS catalog
FROM cut_up;

-- "Symphony no. 5 in C minor, op. 67: II. Andante con moto" is Andante con moto, in there
CREATE OR REPLACE TABLE titled_part AS
SELECT node, coalesce(nullif(trim(regexp_replace(regexp_replace(CASE WHEN starts_with(clean(title), clean(parent_full)) THEN substr(clean(title), len(clean(parent_full)) + 1) WHEN starts_with(clean(title), clean(root_full)) THEN substr(clean(title), len(clean(root_full)) + 1)
    WHEN contains(clean(title), ': ') AND alike(split_part(clean(title), ': ', 1), root_full) >= 0.6 THEN substr(clean(title), position(': ' IN clean(title)) + 2) ELSE clean(title) END, '^[\s:,.–-]+(op\. \d+: )?', ''),
    '^[IVXLC]+[a-z]?\. +(.*)$', CASE WHEN regexp_matches(title, '[IVX]\. (Aufzug|Akt|Act|Acte|Atto|Teil|Part|Scene|Szene|Scena)$') THEN '\0' ELSE '\1' END)), ''), clean(title)) AS name FROM mb_work WHERE len(place) > 0;

-- A song may be there already, under the same name and by the same person
CREATE OR REPLACE TABLE known_song AS
SELECT o.id, w.node, w.work_id FROM own o JOIN mb_work w ON len(w.place) = 0 AND plain(w.title) = plain(o.work) AND NOT o.art AND len(plain(o.work)) > 3
JOIN mb.work_credit c ON c.work_id = w.work_id AND c.role IN ('composer', 'writer', 'librettist') AND (o.composer = '' OR alike(c.artist, o.composer) > 0.6) QUALIFY row_number() OVER (PARTITION BY o.id ORDER BY w.node) = 1;
CREATE OR REPLACE TABLE own_work AS
WITH left_over AS (SELECT o.*, coalesce('w' || r.root || ':' || g.work_id, 'o' || dense_rank() OVER (ORDER BY g.work_id IS NULL, plain(o.composer), plain(o.work))) AS root, g.work_id IS NOT NULL AS known
    FROM own o LEFT JOIN guess g USING (id) LEFT JOIN rooted r ON r.work_id = g.work_id WHERE id NOT IN (SELECT id FROM known_song) AND g.played IS NULL)
SELECT *, CASE WHEN part IS NOT NULL THEN CASE WHEN known THEN 'o' ELSE '' END || root || ':' || dense_rank() OVER (PARTITION BY root ORDER BY plain(part)) END AS child FROM left_over;

-- Albums. Two CDs of one release are one album, and what isn't on a release we know goes by its folder
CREATE OR REPLACE TABLE track AS
WITH placed_in AS (SELECT i.*, s.folder, s.album, s.path, s.track AS no, s.disc AS cd_no, coalesce('m' || i.release_id, 'f' || dense_rank() OVER (ORDER BY i.release_id IS NULL, coalesce(s.album, ''), coalesce(s.folder, ''))) AS rec FROM item i LEFT JOIN song s USING (id))
SELECT *, 't' || replace(id::VARCHAR, '-', 'x') AS node, row_number() OVER (PARTITION BY rec ORDER BY coalesce(disc, cd_no, 1), coalesce(position, no), path) AS place FROM placed_in;

CREATE OR REPLACE TABLE node AS
SELECT m.node, 'wrk' AS kind, NULL AS parent, NULL::BIGINT AS position, t.name, NULL::BIGINT AS file FROM mb_work m JOIN titled_work t USING (node)
UNION ALL SELECT m.node, 'wrk', m.parent, row_number() OVER (PARTITION BY m.parent ORDER BY m.position), p.name, NULL FROM mb_work m JOIN titled_part p USING (node)
UNION ALL SELECT root, 'wrk', NULL, NULL, any_value(work), NULL FROM own_work WHERE NOT known GROUP BY 1
UNION ALL SELECT child, 'wrk', any_value(root), CASE WHEN any_value(known) THEN 1000 ELSE 0 END + row_number() OVER (PARTITION BY any_value(root) ORDER BY min(coalesce(disc, 1) * 1000 + coalesce(track, 0)), child), any_value(part), NULL FROM own_work WHERE child IS NOT NULL GROUP BY 1
UNION ALL SELECT rec, 'rec', NULL, NULL, coalesce(any_value(clean(r.name)), any_value(t.album), any_value(regexp_replace(t.folder, '^.*/', '')), 'Unknown album'), NULL FROM track t LEFT JOIN mb.release r ON r.id = t.release_id GROUP BY 1
UNION ALL SELECT node, 'rec', rec, place, NULL, CASE WHEN id > 0 THEN id END FROM track;

CREATE OR REPLACE TABLE play AS
SELECT t.node AS rec, 'w' || r.root || ':' || p.work_id AS work, row_number() OVER (PARTITION BY t.node ORDER BY m.place, m.node) AS position
FROM plays p JOIN track t USING (id) JOIN rooted r ON r.work_id = p.work_id JOIN mb_work m ON m.root = r.root AND m.work_id = p.work_id
UNION ALL SELECT t.node, k.node, 1 FROM known_song k JOIN track t USING (id)
UNION ALL SELECT t.node, coalesce(o.child, o.root), 1 FROM own_work o JOIN track t USING (id);

-- People. Each has an MBID, or only the name that a file gives
CREATE OR REPLACE TABLE wrote AS
WITH credit AS (SELECT m.node, m.root, len(m.place) AS depth, c.artist_id, CASE WHEN c.role IN ('composer', 'reconstructed by') THEN 'composer' WHEN c.role IN ('arranger', 'orchestrator', 'instrument arranger', 'vocal arranger') THEN 'arranger' ELSE 'librettist' END AS attr
        FROM mb_work m JOIN mb.work_credit c USING (work_id) WHERE c.role IN ('composer', 'reconstructed by', 'arranger', 'orchestrator', 'instrument arranger', 'vocal arranger', 'librettist', 'translator')
    UNION SELECT m.node, m.root, len(m.place), c.artist_id, unnest(['composer', 'librettist']) FROM mb_work m JOIN mb.work_credit c USING (work_id) WHERE c.role = 'writer'
    -- An arrangement is by whoever wrote the original too
    UNION SELECT m.node, m.root, 0, c.artist_id, 'composer' FROM mb_work m JOIN mb.work_link l ON l.other_id = m.work_id AND l.relation IN ('arrangement', 'orchestration') JOIN mb.work_credit c ON c.work_id = l.work_id AND c.role = 'composer' WHERE len(m.place) = 0),
-- What every part has goes on the whole, if that says nothing itself
told AS (SELECT DISTINCT root, attr FROM credit WHERE depth = 0),
parts AS (SELECT root, attr, count(DISTINCT node) AS n FROM credit WHERE depth > 0 GROUP BY 1, 2),
lifted AS (SELECT c.root, c.attr, c.artist_id FROM credit c JOIN parts p ON p.root = c.root AND p.attr = c.attr ANTI JOIN told t ON t.root = c.root AND t.attr = c.attr WHERE c.depth > 0
    GROUP BY c.root, c.attr, c.artist_id HAVING count(DISTINCT c.node) >= 0.9 * any_value(p.n)),
top AS (SELECT root, attr, artist_id FROM credit WHERE depth = 0 UNION SELECT root, attr, artist_id FROM lifted),
top_all AS (SELECT root, attr, list_sort(list(DISTINCT artist_id)) AS who FROM top GROUP BY 1, 2),
part_all AS (SELECT node, root, attr, list_sort(list(DISTINCT artist_id)) AS who FROM credit WHERE depth > 0 GROUP BY 1, 2, 3)
SELECT DISTINCT 'w' || root || ':' || root AS node, attr, artist_id FROM top
UNION SELECT p.node, p.attr, unnest(p.who) FROM part_all p LEFT JOIN top_all t USING (root, attr) WHERE t.who IS DISTINCT FROM p.who;

CREATE OR REPLACE TABLE genre AS
SELECT coalesce(m.root::VARCHAR, nullif(regexp_extract(p.work, '^ow(\d+):', 1), ''), split_part(p.work, ':', 1)) AS root, mode(CASE WHEN regexp_matches(s.genre, 'Classical|Opera') THEN 'Classical' WHEN regexp_matches(s.genre, 'Jazz') THEN 'Jazz' WHEN s.genre IN ('Pop', 'Vocal', 'Singer/Songwriter') THEN 'Pop'
    WHEN s.genre IN ('Rock', 'Alternative & Punk') THEN 'Rock' END) AS genre
FROM play p JOIN track t ON t.node = p.rec JOIN song s ON s.id = t.id LEFT JOIN mb_work m ON m.node = p.work GROUP BY 1;

CREATE OR REPLACE TABLE heard AS
WITH credit AS (SELECT t.node, t.rec, c.artist_id, a.kind, c.role, c.detail, g.genre = 'Classical' AS art,
        count(DISTINCT c.artist_id) FILTER (c.role = 'instrument' AND a.kind = 'Person') OVER (PARTITION BY t.node) AS players, max((c.role IN ('performing orchestra', 'conductor'))::INT) OVER (PARTITION BY t.node) AS led
    FROM track t JOIN mb.recording_credit c USING (recording_id) JOIN mb.artist a ON a.id = c.artist_id LEFT JOIN (SELECT rec, any_value(work) AS work FROM play GROUP BY 1) p ON p.rec = t.node LEFT JOIN mb_work m ON m.node = p.work
    LEFT JOIN genre g ON g.root = coalesce(m.root::VARCHAR, nullif(regexp_extract(p.work, '^ow(\d+):', 1), ''), split_part(p.work, ':', 1)) WHERE c.role IN ('instrument', 'vocal', 'performer', 'performing orchestra', 'conductor'))
SELECT node, rec, artist_id, CASE WHEN role = 'conductor' THEN 'conductor' WHEN coalesce(kind, '') <> 'Person' OR role IN ('performing orchestra', 'performer') THEN 'performer'
        WHEN role = 'vocal' THEN CASE WHEN regexp_matches(coalesce(detail, ''), 'choir|background') THEN 'performer' ELSE 'vocalist' END
        WHEN art AND (players <= 2 OR led = 1 AND players <= 4) THEN 'soloist' ELSE 'performer' END AS attr,
    string_agg(DISTINCT regexp_replace(replace(detail, ' (drum set)', ''), '^(soprano|mezzo-soprano|alto|contralto|countertenor|tenor|baritone|bass-baritone|bass) vocals', '\1'), ', ') FILTER (role IN ('instrument', 'vocal') AND NOT regexp_matches(coalesce(detail, ''), '^(choir vocals|lead vocals|string quartet|strings|solo)$')) AS note
FROM credit GROUP BY 1, 2, 3, 4;

-- Whose album it is: those that the release names, after the composer
CREATE OR REPLACE TABLE whose AS
WITH name AS (SELECT DISTINCT t.rec, r.id AS release_id, unnest(CASE WHEN plain(r.artist) IN (SELECT plain FROM mb.artist) THEN [r.artist] ELSE string_split_regex(CASE WHEN contains(r.artist, '; ') THEN regexp_replace(r.artist, '^.*; ', '') ELSE r.artist END, ', | & | and ') END) AS name, r.artist AS all_of_it FROM track t JOIN mb.release r ON r.id = t.release_id),
heard_there AS (SELECT DISTINCT rec, artist_id FROM heard),
exact AS (SELECT n.rec, h.artist_id, n.name FROM name n JOIN heard_there h USING (rec) JOIN mb.artist a ON a.id = h.artist_id WHERE a.plain = plain(n.name) OR a.plain = plain(regexp_replace(n.name, '^(The|Sir) ', '')) OR plain(regexp_replace(a.name, '^(The|Sir) ', '')) = plain(n.name)
    OR a.plain = plain(n.all_of_it)
    OR EXISTS (FROM mb.artist_alias x WHERE x.artist_id = a.id AND x.plain = plain(n.name))),
other AS (SELECT n.rec, a.id AS artist_id, n.name FROM (SELECT DISTINCT rec, unnest([name, all_of_it]) AS name FROM name WHERE rec NOT IN (SELECT rec FROM exact)) n JOIN mb.artist a ON a.plain = plain(n.name)
    WHERE plain(n.name) NOT IN ('various artists', 'unknown', 'anonymous', 'no artist', '') AND a.plain NOT IN (SELECT plain FROM mb.artist WHERE id IN (SELECT artist_id FROM wrote WHERE attr = 'composer'))
    QUALIFY row_number() OVER (PARTITION BY n.rec, n.name ORDER BY (SELECT count(*) FROM mb.recording_credit c WHERE c.artist_id = a.id) DESC, a.id) = 1),
-- When it names a whole cast, whoever leads it
crowd AS (SELECT DISTINCT rec, artist_id, count(DISTINCT artist_id) OVER (PARTITION BY rec) > 4 AS many FROM exact)
SELECT rec, artist_id FROM crowd c WHERE NOT many OR EXISTS (FROM heard h WHERE h.rec = c.rec AND h.artist_id = c.artist_id AND h.attr IN ('conductor', 'performer')) OR NOT EXISTS (FROM heard h WHERE h.rec = c.rec AND h.attr = 'conductor')
UNION SELECT DISTINCT rec, artist_id FROM other;

-- Names in the files, for whatever nobody has credited: the person of that name whom the library has already, or else the best known
CREATE OR REPLACE MACRO tidy(s) AS trim(regexp_replace(regexp_replace(regexp_replace(s, '\([^)]*\)?', '', 'g'), '^\s*and ', '', 'i'), ' (pf|vn|va|vc|db|cl|fl|ob|hn|hp|org)\.?$', ''));
CREATE OR REPLACE TABLE spoken AS
WITH line AS (SELECT DISTINCT o.root AS node, 'composer' AS attr, regexp_replace(composer, '^(\pL+), (\pL[\pL .]+)$', '\2 \1') AS said FROM own_work o WHERE composer <> '' AND NOT known
    UNION SELECT DISTINCT 'w' || r.root || ':' || r.root, 'composer', regexp_replace(s.composer, '^(\pL+), (\pL[\pL .]+)$', '\2 \1') FROM plays p JOIN rooted r USING (work_id) JOIN song s USING (id)
        WHERE s.composer <> '' AND r.root NOT IN (SELECT m.root FROM wrote w JOIN mb_work m USING (node) WHERE w.attr = 'composer')
    UNION SELECT DISTINCT t.node, 'performer', s.artist FROM track t JOIN song s ON s.id = t.id WHERE t.node NOT IN (SELECT node FROM heard) AND s.artist IS NOT NULL),
called AS (SELECT id AS artist_id, plain FROM mb.artist WHERE plain <> '' UNION SELECT artist_id, plain FROM mb.artist_alias WHERE plain <> ''),
-- "Peter, Paul & Mary" is one name, and "Kempff; Menuhin" isn't
one AS (SELECT DISTINCT said FROM line JOIN called ON called.plain = plain(said)),
want AS (SELECT DISTINCT node, attr, tidy(name) AS name FROM (SELECT node, attr, unnest(CASE WHEN said IN (SELECT said FROM one) THEN [said] ELSE string_split_regex(said, CASE attr WHEN 'composer' THEN '\s*[/&;]\s*|, ' ELSE '\s*[;:/&]\s*|, | - ' END) END) AS name FROM line)),
known AS (SELECT artist_id, count(*) AS n, attr = 'composer' AS writes FROM (SELECT artist_id, attr FROM wrote UNION ALL SELECT artist_id, attr FROM heard) GROUP BY ALL),
near AS (SELECT w.attr, w.name, k.artist_id FROM (SELECT DISTINCT attr, name FROM want) w JOIN known k ON k.writes = (w.attr = 'composer') JOIN called c ON c.artist_id = k.artist_id
    AND (c.plain = plain(w.name) OR (w.attr = 'composer' OR k.n >= 10) AND NOT contains(w.name, ' ') AND split_part(c.plain, ' ', -1) = plain(w.name) OR regexp_matches(w.name, '^\pL\. ?\pL+$') AND left(c.plain, 1) = left(plain(w.name), 1) AND split_part(c.plain, ' ', -1) = split_part(plain(w.name), ' ', -1))
    QUALIFY row_number() OVER (PARTITION BY w.attr, w.name ORDER BY k.n DESC, k.artist_id) = 1),
far AS (SELECT n.name, c.artist_id FROM (SELECT DISTINCT name FROM want WHERE name NOT IN (SELECT name FROM near) AND contains(name, ' ')) n JOIN called c ON c.plain = plain(n.name)
    QUALIFY row_number() OVER (PARTITION BY n.name ORDER BY (SELECT count(*) FROM mb.recording_credit x WHERE x.artist_id = c.artist_id) + (SELECT count(*) FROM mb.work_credit x WHERE x.artist_id = c.artist_id) DESC, c.artist_id) = 1)
SELECT w.node, w.attr, w.name, coalesce(n.artist_id, f.artist_id) AS artist_id FROM want w LEFT JOIN near n USING (attr, name) LEFT JOIN far f ON f.name = w.name
WHERE len(w.name) > 1 AND NOT regexp_matches(w.name, '^(various( artists)?|unknown( artist)?|trad\.?|traditional|anon\.?|anonymous|conductor|orchestra|chorus|spoken word|usa|arr\.?.*)$', 'i');

-- What conducts or sings elsewhere does so here
CREATE OR REPLACE TABLE usual AS SELECT artist_id, attr FROM heard GROUP BY artist_id, attr QUALIFY row_number() OVER (PARTITION BY artist_id ORDER BY count(*) DESC, attr) = 1;

CREATE OR REPLACE TABLE person AS
WITH id AS (SELECT DISTINCT artist_id FROM (SELECT artist_id FROM wrote UNION ALL SELECT artist_id FROM heard UNION ALL SELECT artist_id FROM whose UNION ALL SELECT artist_id FROM spoken) WHERE artist_id IS NOT NULL)
SELECT 'a' || a.id AS who, a.id AS artist_id, CASE WHEN a.kind IS NULL OR a.kind IN ('Person', 'Character') THEN 'person' ELSE 'group' END AS kind,
    clean(name_of(a.name, a.sort_name)) || CASE WHEN row_number() OVER (PARTITION BY lower(clean(name_of(a.name, a.sort_name))) ORDER BY (SELECT count(*) FROM wrote w WHERE w.artist_id = a.id) + (SELECT count(*) FROM heard h WHERE h.artist_id = a.id) DESC, a.id) > 1 THEN ' (' || coalesce(nullif(a.comment, ''), a.id::VARCHAR) || ')' ELSE '' END AS name, a.sort_name, a.gid, a.begin_year AS born
FROM id JOIN mb.artist a ON a.id = id.artist_id WHERE a.plain NOT IN ('traditional', 'anonymous', 'unknown', 'no artist', 'various artists', 'dialogue', 'data', 'christmas music');

-- Every tagging. tag is [kind, name], and value is for the attributes that aren't tags
CREATE OR REPLACE TABLE fact AS
WITH roots AS (SELECT m.*, t.nickname, t.key AS in_key, t.opus, t.catalog, g.genre FROM mb_work m JOIN titled_work t USING (node) LEFT JOIN genre g ON g.root = m.root::VARCHAR),
dated AS (SELECT m.root, max(coalesce(c.end_year, c.begin_year)) FILTER (len(m.place) = 0) AS a, max(coalesce(c.end_year, c.begin_year)) AS b FROM mb_work m JOIN mb.work_credit c ON c.work_id = m.work_id AND c.role IN ('composer', 'writer') GROUP BY 1),
first_out AS (SELECT root, min(year) AS year FROM (SELECT r.root, unnest([x.first_released, w.begin_year, w.end_year]) AS year FROM roots r JOIN mb.recording_work w ON w.work_id = r.work_id JOIN mb.recording x ON x.id = w.recording_id
    UNION ALL SELECT m.root, coalesce(c.begin_year, c.end_year) FROM plays p JOIN item USING (id) JOIN mb_work m USING (work_id) JOIN mb.recording_credit c USING (recording_id) WHERE c.role IN ('instrument', 'vocal', 'performer')) WHERE year > 1880 GROUP BY 1),
credited AS (SELECT node, attr, 'a' || artist_id AS who, NULL AS note FROM wrote UNION ALL SELECT node, attr, 'a' || artist_id, note FROM heard UNION ALL SELECT rec, 'album_artist', 'a' || artist_id, NULL FROM whose
    UNION ALL SELECT s.node, CASE WHEN s.attr = 'performer' THEN coalesce(u.attr, 'performer') ELSE s.attr END, coalesce('a' || s.artist_id, s.name), NULL FROM spoken s LEFT JOIN usual u USING (artist_id)),
-- When it was recorded: the first year that anybody gives
sung AS (SELECT t.node, min(year) AS year FROM track t JOIN (SELECT recording_id, coalesce(begin_year, end_year) AS year FROM mb.recording_credit WHERE role IN ('instrument', 'vocal', 'performer', 'performing orchestra', 'conductor', 'recording')
        UNION ALL SELECT recording_id, coalesce(begin_year, end_year) FROM mb.recording_work) y USING (recording_id) WHERE year > 1880 GROUP BY 1),
kinds AS (SELECT * FROM (VALUES ('Symphony', 'Symphony'), ('Opera', 'Opera'), ('Concerto', 'Concerto'), ('Sonata', 'Sonata'), ('Quartet', 'Quartet'), ('Cantata', 'Cantata'), ('Mass', 'Mass'), ('Oratorio', 'Oratorio'), ('Motet', 'Motet'), ('Overture', 'Overture'),
    ('Ballet', 'Ballet'), ('Suite', 'Suite'), ('Song-cycle', 'Song Cycle'), ('Symphonic poem', 'Symphonic Poem'), ('Étude', 'Étude'), ('Soundtrack', 'Film Score'), ('Song', 'Song')) v(mb_kind, type))
SELECT DISTINCT * FROM (
    SELECT c.node, c.attr, CASE WHEN p.who IS NULL THEN ['person', c.who] ELSE [p.kind, p.name] END AS tag, NULL AS value, c.note FROM credited c LEFT JOIN person p USING (who) WHERE p.who IS NOT NULL OR NOT regexp_matches(c.who, '^a\d+$')
    UNION ALL SELECT DISTINCT w.node, NULL, [NULL, 'Traditional'], NULL, NULL FROM wrote w JOIN mb.artist a ON a.id = w.artist_id WHERE a.plain = 'traditional'
    UNION ALL SELECT node, 'nickname', NULL, nickname, NULL FROM roots WHERE nickname IS NOT NULL
    UNION ALL SELECT node, 'opus_no', NULL, unnest(opus), NULL FROM roots
    UNION ALL SELECT node, 'catalog_no', NULL, unnest(catalog), NULL FROM roots
    UNION ALL SELECT node, NULL, ['key', replace(replace(in_key, 'major', 'Major'), 'minor', 'Minor')], NULL, NULL FROM roots WHERE regexp_matches(in_key, ' (major|minor)$')
    UNION ALL SELECT node, NULL, ['type', CASE WHEN type = 'Quartet' AND regexp_matches(title, 'String Q|Streichq|Quatuor à cordes|2 V', 'i') THEN 'String Quartet' WHEN type = 'Song' AND genre = 'Classical' THEN 'Lied' WHEN type = 'Mass' AND regexp_matches(title, 'requiem', 'i') THEN 'Requiem' ELSE type END], NULL, NULL
        FROM roots JOIN kinds ON mb_kind = kind
    UNION ALL SELECT CASE WHEN g.root ~ '^\d+$' THEN 'w' || g.root || ':' || g.root ELSE g.root END, NULL, ['genre', genre], NULL, NULL FROM genre g WHERE genre IS NOT NULL
    -- The period goes by when the composer was born. With several, by the first
    UNION ALL SELECT r.node, NULL, ['period', CASE WHEN born < 1390 THEN 'Medieval' WHEN born < 1570 THEN 'Renaissance' WHEN born < 1712 THEN 'Baroque' WHEN born <= 1775 THEN 'Classical' WHEN born <= 1855 THEN 'Romantic' WHEN born <= 1873 THEN 'Late Romantic' ELSE 'Modern' END], NULL, NULL
        FROM (SELECT r.node, min(p.born) AS born FROM roots r JOIN wrote w ON w.node = r.node AND w.attr = 'composer' JOIN person p USING (artist_id) WHERE r.genre = 'Classical' AND p.born IS NOT NULL GROUP BY 1) r
    UNION ALL SELECT r.node, 'composed', NULL, lpad(coalesce(d.a, d.b)::VARCHAR, 4, '0'), NULL FROM roots r JOIN dated d USING (root) WHERE coalesce(d.a, d.b) > 800
    UNION ALL SELECT r.node, 'composed', NULL, f.year::VARCHAR, 'Year of the first known recording' FROM roots r JOIN first_out f USING (root) LEFT JOIN dated d USING (root) WHERE coalesce(d.a, d.b) IS NULL AND r.genre IS DISTINCT FROM 'Classical' AND f.year > 1880
        AND NOT EXISTS (FROM wrote w JOIN mb.artist a ON a.id = w.artist_id WHERE w.node = r.node AND a.plain = 'traditional')
    UNION ALL SELECT node, 'mbid', NULL, gid, NULL FROM mb_work
    UNION ALL SELECT DISTINCT t.rec, 'mbid', NULL, r.gid, NULL FROM track t JOIN mb.release r ON r.id = t.release_id
    UNION ALL SELECT t.node, 'mbid', NULL, r.gid, NULL FROM track t JOIN mb.recording r ON r.id = t.recording_id
    UNION ALL SELECT DISTINCT t.rec, 'released', NULL, r.year::VARCHAR, NULL FROM track t JOIN mb.release r ON r.id = t.release_id WHERE r.year > 1880
    UNION ALL SELECT t.rec, 'released', NULL, mode(s.year)::VARCHAR, 'The year in the files, which may be of another edition' FROM track t JOIN song s USING (id) LEFT JOIN mb.release r ON r.id = t.release_id
        WHERE (r.year IS NULL OR r.year <= 1880) AND s.year > 1880 GROUP BY 1
    UNION ALL SELECT DISTINCT rec, NULL, [NULL, 'Album'], NULL, NULL FROM track
    UNION ALL SELECT node, 'recorded', NULL, year::VARCHAR, NULL FROM sung
    UNION ALL SELECT DISTINCT t.node, NULL, ['variant', v], NULL, NULL FROM plays p JOIN track t USING (id), unnest(['Live', 'Cover', 'Instrumental']) AS x(v) WHERE contains(p.detail, lower(v))
    UNION ALL SELECT node, NULL, [NULL, 'Needs Review'], NULL, NULL FROM track WHERE how = 'nothing');

-- What is true of every track of an album is said once, of the album
CREATE OR REPLACE TABLE lifted AS
WITH size AS (SELECT rec, count(*) AS n FROM track GROUP BY 1)
SELECT t.rec, f.attr, f.tag, f.value, f.note FROM fact f JOIN track t USING (node) JOIN size USING (rec) WHERE f.attr IS DISTINCT FROM 'mbid' GROUP BY 1, 2, 3, 4, 5 HAVING count(DISTINCT t.node) = any_value(n);
DELETE FROM fact USING track t, lifted l WHERE fact.node = t.node AND l.rec = t.rec AND l.attr IS NOT DISTINCT FROM fact.attr AND l.tag IS NOT DISTINCT FROM fact.tag AND l.value IS NOT DISTINCT FROM fact.value AND l.note IS NOT DISTINCT FROM fact.note;
INSERT INTO fact SELECT * FROM lifted;
DELETE FROM fact WHERE node NOT IN (SELECT node FROM node);
