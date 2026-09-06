-- amusic schema. Things, links, tags, properties.
--
-- Each kind of thing has its own table (comp, rec, span, media, person, grp,
-- tag); there is no shared node table. Every thing has an id (a prefixed random
-- string, checked per table), a name, and an optional description. Derived
-- queries live in src/db/queries.ts.
-- Link types and property keys are not declared here yet; that becomes a
-- global schema configuration later.
-- Ordering columns are `sort_order`: fractional-indexing strings that sort
-- lexicographically, so an item can be inserted between two others without
-- renumbering. Foreign keys, where present, RESTRICT; deletes are the
-- application's job.

PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

-- A piece of music. Hierarchical: a movement's parent is its symphony. A comp
-- with no parent is a work. sort_order orders siblings.
CREATE TABLE IF NOT EXISTS comp (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'cmp_*'),
  parent_id   TEXT REFERENCES comp(id) ON DELETE RESTRICT,
  sort_order  TEXT,
  name        TEXT NOT NULL,
  description TEXT,
  CHECK (parent_id IS NULL OR sort_order IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS comp_parent_sort ON comp(parent_id, sort_order) WHERE parent_id IS NOT NULL;

-- A performance, played end to end. Its structure is its spans, its people
-- are links, its facts are properties.
CREATE TABLE IF NOT EXISTS rec (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'rec_*'),
  name        TEXT NOT NULL,
  description TEXT
) STRICT;

-- A file. A "sample" is one PCM value per channel; offsets elsewhere are in
-- this file's sample_rate. One file may carry more than one rec.
CREATE TABLE IF NOT EXISTS media (
  id                       TEXT PRIMARY KEY CHECK (id GLOB 'med_*'),
  name                     TEXT NOT NULL,
  kind                     TEXT NOT NULL DEFAULT 'audio' CHECK (kind IN ('audio','video')),
  location                 TEXT,
  sample_rate              INTEGER,
  duration_samples         INTEGER,             -- estimated from ms on import; exact once probed
  channels                 INTEGER,
  bit_depth                INTEGER,
  codec                    TEXT,
  container                TEXT,
  bit_rate                 INTEGER,
  size_bytes               INTEGER,
  encoder_delay_samples    INTEGER,
  encoder_padding_samples  INTEGER,
  content_hash             TEXT,
  description              TEXT
) STRICT;

-- A half-open sample range [start_sample, end_sample) of one media file, in
-- one rec, performing one comp — or none (applause, intermission), in which
-- case `name` says what it is; otherwise name may be NULL and the comp's name
-- serves. end_sample NULL = to the end of the file. sort_order orders the
-- rec's spans. Triggers at the bottom enforce: contiguity of same-media spans,
-- no interleaving of files, no overlap between recs, in-bounds ends, and that
-- geometry is never updated in place (replace a rec's spans wholesale).
CREATE TABLE IF NOT EXISTS span (
  id           TEXT PRIMARY KEY CHECK (id GLOB 'spn_*'),
  rec_id       TEXT NOT NULL REFERENCES rec(id) ON DELETE RESTRICT,
  sort_order   TEXT NOT NULL,
  media_id     TEXT NOT NULL REFERENCES media(id) ON DELETE RESTRICT,
  start_sample INTEGER NOT NULL CHECK (start_sample >= 0),
  end_sample   INTEGER,
  comp_id      TEXT REFERENCES comp(id) ON DELETE RESTRICT,
  name         TEXT,
  description  TEXT,
  UNIQUE (rec_id, sort_order),
  CHECK (end_sample IS NULL OR end_sample > start_sample)
) STRICT;
CREATE INDEX IF NOT EXISTS span_media ON span(media_id, start_sample);
CREATE INDEX IF NOT EXISTS span_comp ON span(comp_id);

-- A person, in any role: composer, conductor, singer, poet. Roles are links.
CREATE TABLE IF NOT EXISTS person (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'psn_*'),
  name        TEXT NOT NULL,
  sort_name   TEXT,
  description TEXT
) STRICT;

-- An orchestra, choir, quartet, band, duo. Table is grp because group is a
-- SQL keyword.
CREATE TABLE IF NOT EXISTS grp (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'grp_*'),
  name        TEXT NOT NULL,
  sort_name   TEXT,
  description TEXT
) STRICT;

-- A boolean label. name is what the UI shows ("string quartet"); the handle
-- (`string_quartet`) is what people type. Category groups tags for display
-- (form, genre, era, instrumentation, voice, performance, theme, role, meta).
CREATE TABLE IF NOT EXISTS tag (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'tag_*'),
  name        TEXT NOT NULL,
  category    TEXT NOT NULL,
  description TEXT
) STRICT;

-- Every thing: id, kind, name, description. For lookup by id and for
-- application-level cascade deletes with confirmation. The only view.
CREATE VIEW IF NOT EXISTS node_v AS
SELECT id, 'comp'   AS kind, name, description FROM comp   UNION ALL
SELECT id, 'rec'    AS kind, name, description FROM rec    UNION ALL
SELECT id, 'span'   AS kind, name, description FROM span   UNION ALL
SELECT id, 'media'  AS kind, name, description FROM media  UNION ALL
SELECT id, 'person' AS kind, name, description FROM person UNION ALL
SELECT id, 'group'  AS kind, name, description FROM grp    UNION ALL
SELECT id, 'tag'    AS kind, name, description FROM tag;

-- Typed names for things: `mahler`, `vpo`, `concerto`. Unique across all kinds.
-- People, groups and tags have them; other things usually don't. A thing may
-- have several; extra ones are aliases.
CREATE TABLE IF NOT EXISTS handle (
  handle TEXT PRIMARY KEY CHECK (handle GLOB '[a-z0-9]*' AND handle NOT GLOB '*[^a-z0-9_]*'),
  id     TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS handle_id ON handle(id);

-- A directed, typed edge with a free-text label, read "on_id <type> to_id":
-- rec conducted_by Solti; rec sung_by Nilsson "Brünnhilde, soprano".
-- sort_order is billing order among a thing's links of one type.
CREATE TABLE IF NOT EXISTS link (
  id         TEXT PRIMARY KEY CHECK (id GLOB 'lnk_*'),
  type       TEXT NOT NULL CHECK (type GLOB '[a-z]*' AND type NOT GLOB '*[^a-z0-9_]*'),
  on_id      TEXT NOT NULL,
  to_id      TEXT NOT NULL,
  label      TEXT,
  sort_order TEXT,
  CHECK (on_id <> to_id)
) STRICT;
CREATE INDEX IF NOT EXISTS link_on ON link(on_id, type);
CREATE INDEX IF NOT EXISTS link_to ON link(to_id, type);
CREATE UNIQUE INDEX IF NOT EXISTS link_unique ON link(type, on_id, to_id, COALESCE(label, ''));

-- A tag on a thing.
CREATE TABLE IF NOT EXISTS tagging (
  node_id TEXT NOT NULL,
  tag_id  TEXT NOT NULL REFERENCES tag(id) ON DELETE RESTRICT,
  PRIMARY KEY (node_id, tag_id)
) STRICT;
CREATE INDEX IF NOT EXISTS tagging_tag ON tagging(tag_id);

-- Tagging X also means Y. Transitive.
CREATE TABLE IF NOT EXISTS tag_implication (
  tag_id         TEXT NOT NULL REFERENCES tag(id) ON DELETE RESTRICT,
  implied_tag_id TEXT NOT NULL REFERENCES tag(id) ON DELETE RESTRICT,
  PRIMARY KEY (tag_id, implied_tag_id),
  CHECK (tag_id <> implied_tag_id)
) STRICT;

-- A key=value fact on a thing: key=E minor, composed=1741. Several values per
-- key allowed. Values are strings; the app knows which keys are numeric.
CREATE TABLE IF NOT EXISTS property (
  node_id TEXT NOT NULL,
  key     TEXT NOT NULL CHECK (key GLOB '[a-z]*' AND key NOT GLOB '*[^a-z0-9_]*'),
  value   TEXT NOT NULL,
  PRIMARY KEY (node_id, key, value)
) STRICT;
CREATE INDEX IF NOT EXISTS property_key ON property(key, value);

-- Span invariants. "prev"/"next" mean the rec's neighbouring spans in sort_order.
CREATE TRIGGER IF NOT EXISTS span_insert_check BEFORE INSERT ON span
BEGIN
  SELECT RAISE(ABORT, 'span: end_sample beyond media duration')
   WHERE NEW.end_sample IS NOT NULL
     AND NEW.end_sample > (SELECT duration_samples FROM media WHERE id = NEW.media_id);

  SELECT RAISE(ABORT, 'span: not contiguous with previous span on the same media')
   WHERE EXISTS (SELECT 1 FROM (SELECT media_id, end_sample FROM span WHERE rec_id = NEW.rec_id AND sort_order < NEW.sort_order ORDER BY sort_order DESC LIMIT 1) p
                  WHERE p.media_id = NEW.media_id AND p.end_sample IS NOT NEW.start_sample);

  SELECT RAISE(ABORT, 'span: not contiguous with next span on the same media')
   WHERE EXISTS (SELECT 1 FROM (SELECT media_id, start_sample FROM span WHERE rec_id = NEW.rec_id AND sort_order > NEW.sort_order ORDER BY sort_order LIMIT 1) n
                  WHERE n.media_id = NEW.media_id AND n.start_sample IS NOT NEW.end_sample);

  SELECT RAISE(ABORT, 'span: a rec''s spans on one media must be consecutive')
   WHERE EXISTS (SELECT 1 FROM span o WHERE o.rec_id = NEW.rec_id AND o.media_id = NEW.media_id)
     AND NEW.media_id IS NOT (SELECT media_id FROM span WHERE rec_id = NEW.rec_id AND sort_order < NEW.sort_order ORDER BY sort_order DESC LIMIT 1)
     AND NEW.media_id IS NOT (SELECT media_id FROM span WHERE rec_id = NEW.rec_id AND sort_order > NEW.sort_order ORDER BY sort_order LIMIT 1);

  SELECT RAISE(ABORT, 'span: overlaps a span of another rec on the same media')
   WHERE EXISTS (SELECT 1 FROM span o JOIN media m ON m.id = o.media_id
                  WHERE o.media_id = NEW.media_id AND o.rec_id <> NEW.rec_id
                    AND o.start_sample < COALESCE(NEW.end_sample, m.duration_samples, 9223372036854775807)
                    AND COALESCE(o.end_sample, m.duration_samples, 9223372036854775807) > NEW.start_sample);
END;

CREATE TRIGGER IF NOT EXISTS span_geometry_immutable BEFORE UPDATE OF rec_id, sort_order, media_id, start_sample, end_sample ON span
BEGIN
  SELECT RAISE(ABORT, 'span: geometry is immutable; replace the rec''s spans wholesale');
END;

CREATE TRIGGER IF NOT EXISTS span_delete_check BEFORE DELETE ON span
BEGIN
  SELECT RAISE(ABORT, 'span: deleting this span would open a gap; delete from the ends')
   WHERE OLD.media_id IS (SELECT media_id FROM span WHERE rec_id = OLD.rec_id AND sort_order < OLD.sort_order ORDER BY sort_order DESC LIMIT 1)
     AND OLD.media_id IS (SELECT media_id FROM span WHERE rec_id = OLD.rec_id AND sort_order > OLD.sort_order ORDER BY sort_order LIMIT 1);
END;
