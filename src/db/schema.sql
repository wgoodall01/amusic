-- amusic schema
--
-- Design principles
--   * Comps (compositions) and Recs (recordings) are the primary axes. Albums
--     survive only as `release`: provenance, not organization.
--   * Static columns hold only what is structural (hierarchy, identity, credits,
--     media). Everything descriptive (form, key, era, instrumentation, dates,
--     labels...) is a tag — see the "Tags" section.
--   * Every first-class row is also a `node`, giving one ID space so tags,
--     credits, aliases and external IDs can point at *anything* with a real
--     foreign key. This is what makes the whole thing feel like a small
--     property graph on top of SQLite.
--
-- Conventions: STRICT tables; `ANY` columns hold tag values so integers,
-- reals and text keep their native type (SQLite ≥ 3.37).

PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

---------------------------------------------------------------------------
-- Nodes
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS node (
  id         INTEGER PRIMARY KEY,
  kind       TEXT NOT NULL CHECK (kind IN ('comp','rec','span','person','ensemble','release','media')),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

-- Alternative names for any node: translated titles, nicknames ("Emperor"),
-- spelling variants ("Rachmaninoff"). Used for search and import matching.
CREATE TABLE IF NOT EXISTS alias (
  id      INTEGER PRIMARY KEY,
  node_id INTEGER NOT NULL REFERENCES node(id) ON DELETE CASCADE,
  name    TEXT NOT NULL,
  kind    TEXT,            -- 'nickname' | 'translation' | 'spelling' | 'catalog' | NULL
  UNIQUE (node_id, name)
) STRICT;
CREATE INDEX IF NOT EXISTS alias_name ON alias(name COLLATE NOCASE);

-- Identifiers in other systems (MusicBrainz, IMSLP, Wikidata, iTunes ...).
CREATE TABLE IF NOT EXISTS external_id (
  node_id INTEGER NOT NULL REFERENCES node(id) ON DELETE CASCADE,
  source  TEXT NOT NULL,   -- 'musicbrainz' | 'imslp' | 'wikidata' | 'itunes' | ...
  value   TEXT NOT NULL,
  PRIMARY KEY (node_id, source, value)
) STRICT;
CREATE INDEX IF NOT EXISTS external_id_lookup ON external_id(source, value);

---------------------------------------------------------------------------
-- Comp: something a composer (or composers, or tradition) wrote.
-- Hierarchical. A comp with no parent is a Work.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS comp (
  id        INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  parent_id INTEGER REFERENCES comp(id) ON DELETE CASCADE,
  position  INTEGER,                 -- 1-based order within parent
  title     TEXT NOT NULL,
  notes     TEXT,
  CHECK (parent_id IS NULL OR position IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS comp_parent_position ON comp(parent_id, position) WHERE parent_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS comp_title ON comp(title COLLATE NOCASE);

---------------------------------------------------------------------------
-- Rec: a performance, played end to end. Sit down for a four-hour Ring: that
-- is one rec. A rec is NOT an album: it has uniform performers and occasion,
-- because spans inherit its tags and credits. A compilation is many recs.
--
-- A rec is flat. Its structure comes from its ordered spans, each of which
-- points at a comp (or at nothing: applause, an intermission, the conductor
-- talking). Whether a rec "is a recording of" a work is derived: it has a
-- span whose comp is that work or something inside it.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS rec (
  id    INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  title TEXT,                        -- "Solti / Vienna Philharmonic, 1965"
  notes TEXT
) STRICT;

---------------------------------------------------------------------------
-- Media: a file. Audio, or occasionally video. A file may carry more than
-- one rec (two performances back to back on one tape), which is why spans,
-- not media, know which rec they belong to.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS media (
  id                       INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  kind                     TEXT NOT NULL DEFAULT 'audio' CHECK (kind IN ('audio','video')),
  location                 TEXT,                -- URL/path as imported
  sample_rate              INTEGER,             -- Hz; all sample offsets below are in this unit
  duration_samples         INTEGER,             -- estimated from ms on import; exact once probed
  channels                 INTEGER,
  bit_depth                INTEGER,
  codec                    TEXT,                -- 'aac' | 'alac' | 'mp3' | 'pcm_s16le' | ...
  container                TEXT,                -- 'm4a' | 'mp4' | 'mp3' | 'wav' | ...
  bit_rate                 INTEGER,             -- kbps
  size_bytes               INTEGER,
  encoder_delay_samples    INTEGER,             -- AAC priming (iTunSMPB), for gapless rendering
  encoder_padding_samples  INTEGER,
  content_hash             TEXT,                -- for the render cache; NULL until probed
  source                   TEXT NOT NULL DEFAULT 'itunes',
  source_id                TEXT,                -- iTunes "Persistent ID"
  source_title             TEXT,                -- raw title from the source, kept for auditing
  source_json              TEXT,                -- the full raw source record
  UNIQUE (source, source_id)
) STRICT;

---------------------------------------------------------------------------
-- Span: a half-open sample range [start_sample, end_sample) of one media
-- file, belonging to one rec, performing one comp (or none).
--
-- Invariants (triggers below; SQLite CHECK cannot see other rows):
--   1. contiguity  — consecutive spans of a rec on the same media abut exactly
--   2. no interleave — a rec's spans on one media occupy a contiguous run of positions
--   3. no overlap  — spans of different recs on one media never overlap
--   4. in bounds   — end_sample ≤ media.duration_samples
--   5. immutable geometry — position/media/start/end are never UPDATEd; a rec's
--      spans are replaced wholesale, in order, inside one transaction
--      (AmusicDb.replaceRecSpans). Only comp_id/title/notes may change in place.
-- end_sample NULL means "to the end of the media", so re-probing a file's
-- exact length never strands a span.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS span (
  id           INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  rec_id       INTEGER NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  position     INTEGER NOT NULL,
  media_id     INTEGER NOT NULL REFERENCES media(id) ON DELETE RESTRICT,
  start_sample INTEGER NOT NULL CHECK (start_sample >= 0),
  end_sample   INTEGER,
  comp_id      INTEGER REFERENCES comp(id) ON DELETE SET NULL,
  title        TEXT,                 -- for comp-less spans: "Applause", "Intermission"
  notes        TEXT,
  UNIQUE (rec_id, position),
  CHECK (end_sample IS NULL OR end_sample > start_sample)
) STRICT;
CREATE INDEX IF NOT EXISTS span_media ON span(media_id, start_sample);
CREATE INDEX IF NOT EXISTS span_comp ON span(comp_id);

CREATE TRIGGER IF NOT EXISTS span_insert_check BEFORE INSERT ON span
BEGIN
  SELECT RAISE(ABORT, 'span: end_sample beyond media duration')
   WHERE NEW.end_sample IS NOT NULL
     AND NEW.end_sample > (SELECT duration_samples FROM media WHERE id = NEW.media_id);

  SELECT RAISE(ABORT, 'span: not contiguous with previous span on the same media')
   WHERE EXISTS (SELECT 1 FROM span p
                  WHERE p.rec_id = NEW.rec_id AND p.position = NEW.position - 1
                    AND p.media_id = NEW.media_id AND p.end_sample IS NOT NEW.start_sample);

  SELECT RAISE(ABORT, 'span: not contiguous with next span on the same media')
   WHERE EXISTS (SELECT 1 FROM span n
                  WHERE n.rec_id = NEW.rec_id AND n.position = NEW.position + 1
                    AND n.media_id = NEW.media_id AND n.start_sample IS NOT NEW.end_sample);

  SELECT RAISE(ABORT, 'span: a rec''s spans on one media must be consecutive')
   WHERE EXISTS (SELECT 1 FROM span o WHERE o.rec_id = NEW.rec_id AND o.media_id = NEW.media_id)
     AND NEW.position NOT IN (
       (SELECT MIN(position) - 1 FROM span o WHERE o.rec_id = NEW.rec_id AND o.media_id = NEW.media_id),
       (SELECT MAX(position) + 1 FROM span o WHERE o.rec_id = NEW.rec_id AND o.media_id = NEW.media_id));

  SELECT RAISE(ABORT, 'span: overlaps a span of another rec on the same media')
   WHERE EXISTS (SELECT 1 FROM span o JOIN media m ON m.id = o.media_id
                  WHERE o.media_id = NEW.media_id AND o.rec_id <> NEW.rec_id
                    AND o.start_sample < COALESCE(NEW.end_sample, m.duration_samples, 9223372036854775807)
                    AND COALESCE(o.end_sample, m.duration_samples, 9223372036854775807) > NEW.start_sample);
END;

CREATE TRIGGER IF NOT EXISTS span_geometry_immutable BEFORE UPDATE OF rec_id, position, media_id, start_sample, end_sample ON span
BEGIN
  SELECT RAISE(ABORT, 'span: geometry is immutable; replace the rec''s spans wholesale');
END;

-- Deleting a span from the middle of a same-media run would open a gap.
-- Deleting from either end (or during a rec cascade) is fine.
CREATE TRIGGER IF NOT EXISTS span_delete_check BEFORE DELETE ON span
BEGIN
  SELECT RAISE(ABORT, 'span: deleting this span would open a gap; delete from the ends')
   WHERE EXISTS (SELECT 1 FROM rec WHERE id = OLD.rec_id)
     AND EXISTS (SELECT 1 FROM span p WHERE p.rec_id = OLD.rec_id AND p.position = OLD.position - 1 AND p.media_id = OLD.media_id)
     AND EXISTS (SELECT 1 FROM span n WHERE n.rec_id = OLD.rec_id AND n.position = OLD.position + 1 AND n.media_id = OLD.media_id);
END;

---------------------------------------------------------------------------
-- Release: an album / box / single. Provenance only.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS release (
  id    INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  title TEXT NOT NULL,
  notes TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS release_item (
  release_id INTEGER NOT NULL REFERENCES release(id) ON DELETE CASCADE,
  media_id   INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  disc       INTEGER,
  track      INTEGER,
  PRIMARY KEY (release_id, media_id)
) STRICT;

---------------------------------------------------------------------------
-- People and ensembles. One person may compose, conduct and play; the
-- role lives on the credit, not the person.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS person (
  id        INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  sort_name TEXT,
  notes     TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS person_name ON person(name COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS ensemble (
  id        INTEGER PRIMARY KEY REFERENCES node(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  sort_name TEXT,
  notes     TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS ensemble_name ON ensemble(name COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS ensemble_member (
  id          INTEGER PRIMARY KEY,
  ensemble_id INTEGER NOT NULL REFERENCES ensemble(id) ON DELETE CASCADE,
  person_id   INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  detail      TEXT,           -- 'first violin', 'bass', 'vocals, guitar'
  from_year   INTEGER,
  to_year     INTEGER
) STRICT;

-- Credit roles. A small controlled vocabulary; add rows, not columns.
CREATE TABLE IF NOT EXISTS role (
  name        TEXT PRIMARY KEY,
  applies_to  TEXT NOT NULL CHECK (applies_to IN ('comp','rec','release','any')),
  description TEXT
) STRICT;

-- A credit links a comp/rec/release to a person or an ensemble in a role.
CREATE TABLE IF NOT EXISTS credit (
  id          INTEGER PRIMARY KEY,
  node_id     INTEGER NOT NULL REFERENCES node(id) ON DELETE CASCADE,
  person_id   INTEGER REFERENCES person(id) ON DELETE CASCADE,
  ensemble_id INTEGER REFERENCES ensemble(id) ON DELETE CASCADE,
  role        TEXT NOT NULL REFERENCES role(name),
  detail      TEXT,           -- instrument, voice type, character sung, "completed from sketches" ...
  position    INTEGER,        -- billing order
  CHECK ((person_id IS NULL) <> (ensemble_id IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS credit_node ON credit(node_id);
CREATE INDEX IF NOT EXISTS credit_person ON credit(person_id);
CREATE INDEX IF NOT EXISTS credit_ensemble ON credit(ensemble_id);

---------------------------------------------------------------------------
-- Tags (curated vocabulary, aliases, implications, values)
--
--   * A tag has a unique normalized name (lower_snake_case) and a category.
--   * Aliases redirect old/alternative names to a canonical tag.
--   * Implications: tagging X also means Y. They chain (transitive) and are
--     resolved at query time by the `node_tag` view, so the stored `tagging`
--     rows are always exactly what a human asserted.
--   * Values: a tag may carry a value (`key=E minor`, `opus=16`). Implications
--     may match on a value and may set a value on the implied tag
--     (`key=E minor` ⇒ `mode=minor`), which gives the graph-database feel.
---------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS tag_category (
  name        TEXT PRIMARY KEY,
  description TEXT,
  sort_order  INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE IF NOT EXISTS tag (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL UNIQUE CHECK (name GLOB '[a-z0-9]*' AND name NOT GLOB '*[^a-z0-9_.-]*'),
  category    TEXT NOT NULL REFERENCES tag_category(name),
  value_type  TEXT NOT NULL DEFAULT 'none' CHECK (value_type IN ('none','text','integer','real')),
  description TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS tag_alias (
  alias  TEXT PRIMARY KEY,
  tag_id INTEGER NOT NULL REFERENCES tag(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE IF NOT EXISTS tag_implication (
  id             INTEGER PRIMARY KEY,
  tag_id         INTEGER NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  value          ANY,          -- NULL: fires for any value of tag_id
  implied_tag_id INTEGER NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  implied_value  ANY,          -- NULL: implied tag carries no value
  CHECK (tag_id <> implied_tag_id)
) STRICT;
CREATE INDEX IF NOT EXISTS tag_implication_tag ON tag_implication(tag_id);

CREATE TABLE IF NOT EXISTS tagging (
  id      INTEGER PRIMARY KEY,
  node_id INTEGER NOT NULL REFERENCES node(id) ON DELETE CASCADE,
  tag_id  INTEGER NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  value   ANY,
  source  TEXT                 -- 'seed' | 'import' | 'user' | 'agent' — who asserted it
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS tagging_unique_valued ON tagging(node_id, tag_id, value) WHERE value IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS tagging_unique_bare   ON tagging(node_id, tag_id) WHERE value IS NULL;
CREATE INDEX IF NOT EXISTS tagging_tag ON tagging(tag_id, value);

---------------------------------------------------------------------------
-- Views
---------------------------------------------------------------------------

-- Effective tags: asserted tags plus everything they imply, transitively.
-- depth 0 = asserted directly; via_tag_id = the tag that implied it.
CREATE VIEW IF NOT EXISTS node_tag AS
WITH RECURSIVE eff(node_id, tag_id, value, depth, via_tag_id) AS (
  SELECT node_id, tag_id, value, 0, NULL FROM tagging
  UNION
  SELECT eff.node_id, i.implied_tag_id, i.implied_value, eff.depth + 1, eff.tag_id
  FROM eff
  JOIN tag_implication i
    ON i.tag_id = eff.tag_id
   AND (i.value IS NULL OR i.value = eff.value)
  WHERE eff.depth < 16
)
SELECT node_id, tag_id, value, MIN(depth) AS depth, via_tag_id
FROM eff
GROUP BY node_id, tag_id, value;

-- Same, with names, for humans and ad-hoc SQL.
CREATE VIEW IF NOT EXISTS node_tag_named AS
SELECT nt.node_id, n.kind AS node_kind, t.name AS tag, t.category, nt.value, nt.depth,
       (SELECT name FROM tag WHERE id = nt.via_tag_id) AS via
FROM node_tag nt
JOIN tag t ON t.id = nt.tag_id
JOIN node n ON n.id = nt.node_id;

-- Works are comps with no parent.
CREATE VIEW IF NOT EXISTS work AS
SELECT * FROM comp WHERE parent_id IS NULL;

-- Comp ancestry (depth 0 = self), for inheriting credits/tags and finding the work.
CREATE VIEW IF NOT EXISTS comp_ancestor AS
WITH RECURSIVE a(comp_id, ancestor_id, depth) AS (
  SELECT id, id, 0 FROM comp
  UNION ALL
  SELECT a.comp_id, c.parent_id, a.depth + 1 FROM a JOIN comp c ON c.id = a.ancestor_id WHERE c.parent_id IS NOT NULL
)
SELECT * FROM a;

-- Root work of every comp, and readable "Work › Part › Movement" path.
CREATE VIEW IF NOT EXISTS comp_path AS
WITH RECURSIVE p(id, work_id, path, depth) AS (
  SELECT id, id, title, 0 FROM comp WHERE parent_id IS NULL
  UNION ALL
  SELECT c.id, p.work_id, p.path || ' › ' || c.title, p.depth + 1 FROM comp c JOIN p ON c.parent_id = p.id
)
SELECT * FROM p;

-- Credits visible on a comp: its own plus those inherited from ancestors.
CREATE VIEW IF NOT EXISTS comp_credit AS
SELECT ca.comp_id, cr.*, ca.depth AS inherited_depth
FROM comp_ancestor ca JOIN credit cr ON cr.node_id = ca.ancestor_id;

-- Credits visible on a span: its own plus the rec's.
CREATE VIEW IF NOT EXISTS span_credit AS
SELECT s.id AS span_id, cr.*, (cr.node_id = s.rec_id) AS inherited
FROM span s JOIN credit cr ON cr.node_id IN (s.id, s.rec_id);

-- Effective tags of a span: its own plus the rec's (both already implication-closed).
CREATE VIEW IF NOT EXISTS span_tag AS
SELECT s.id AS span_id, nt.tag_id, nt.value, MIN(nt.depth) AS depth, MIN(nt.node_id = s.rec_id) AS inherited
FROM span s JOIN node_tag nt ON nt.node_id IN (s.id, s.rec_id)
GROUP BY s.id, nt.tag_id, nt.value;

-- Spans with their effective end and positions in seconds, in playback order.
CREATE VIEW IF NOT EXISTS span_interval AS
SELECT s.id, s.rec_id, s.position, s.media_id, s.comp_id, s.title,
       s.start_sample,
       COALESCE(s.end_sample, m.duration_samples) AS end_sample,
       s.end_sample IS NULL AS to_media_end,
       COALESCE(s.end_sample, m.duration_samples) - s.start_sample AS length_samples,
       s.start_sample * 1.0 / m.sample_rate AS start_s,
       COALESCE(s.end_sample, m.duration_samples) * 1.0 / m.sample_rate AS end_s,
       (COALESCE(s.end_sample, m.duration_samples) - s.start_sample) * 1.0 / m.sample_rate AS length_s
FROM span s JOIN media m ON m.id = s.media_id;

-- The media files a rec uses, in order (derived; not stored).
CREATE VIEW IF NOT EXISTS rec_media AS
SELECT rec_id, media_id, MIN(position) AS first_position, MIN(start_sample) AS start_sample, MAX(COALESCE(end_sample, 9223372036854775807)) AS end_sample_or_max
FROM span GROUP BY rec_id, media_id;

CREATE VIEW IF NOT EXISTS rec_duration AS
SELECT rec_id, SUM(length_s) AS length_s, COUNT(*) AS spans, COUNT(DISTINCT media_id) AS files
FROM span_interval GROUP BY rec_id;

-- Which recs perform (some of) which comps. A rec performing a movement also
-- appears against the work, so "recordings of X" is one lookup.
CREATE VIEW IF NOT EXISTS rec_comp AS
SELECT DISTINCT s.rec_id, ca.ancestor_id AS comp_id
FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id;

-- Playback resolution: for a comp, every span that plays it.
--   exact    span.comp_id = comp
--   within   span performs a descendant of comp (play all of them, in order)
--   superset span performs an ancestor of comp and was never cut finer
--            (the "shortest superset": play it whole, tell the user)
CREATE VIEW IF NOT EXISTS span_for_comp AS
SELECT c.id AS comp_id, s.rec_id, s.id AS span_id, s.position,
       CASE WHEN s.comp_id = c.id THEN 'exact'
            WHEN EXISTS (SELECT 1 FROM comp_ancestor a WHERE a.comp_id = s.comp_id AND a.ancestor_id = c.id) THEN 'within'
            ELSE 'superset' END AS relation,
       CASE WHEN s.comp_id = c.id THEN 0
            ELSE COALESCE((SELECT depth FROM comp_ancestor a WHERE a.comp_id = s.comp_id AND a.ancestor_id = c.id),
                          (SELECT depth FROM comp_ancestor a WHERE a.comp_id = c.id AND a.ancestor_id = s.comp_id)) END AS distance
FROM comp c JOIN span s
  ON s.comp_id = c.id
  OR s.comp_id IN (SELECT comp_id FROM comp_ancestor WHERE ancestor_id = c.id)
  OR s.comp_id IN (SELECT ancestor_id FROM comp_ancestor WHERE comp_id = c.id);

---------------------------------------------------------------------------
-- Keep the node table honest when entity rows go away.
---------------------------------------------------------------------------
CREATE TRIGGER IF NOT EXISTS span_node_cleanup     AFTER DELETE ON span     BEGIN DELETE FROM node WHERE id = OLD.id; END;
CREATE TRIGGER IF NOT EXISTS rec_node_cleanup      AFTER DELETE ON rec      BEGIN DELETE FROM node WHERE id = OLD.id; END;
CREATE TRIGGER IF NOT EXISTS media_node_cleanup    AFTER DELETE ON media    BEGIN DELETE FROM node WHERE id = OLD.id; END;
CREATE TRIGGER IF NOT EXISTS comp_node_cleanup     AFTER DELETE ON comp     BEGIN DELETE FROM node WHERE id = OLD.id; END;
CREATE TRIGGER IF NOT EXISTS person_node_cleanup   AFTER DELETE ON person   BEGIN DELETE FROM node WHERE id = OLD.id; END;
CREATE TRIGGER IF NOT EXISTS ensemble_node_cleanup AFTER DELETE ON ensemble BEGIN DELETE FROM node WHERE id = OLD.id; END;
CREATE TRIGGER IF NOT EXISTS release_node_cleanup  AFTER DELETE ON release  BEGIN DELETE FROM node WHERE id = OLD.id; END;

