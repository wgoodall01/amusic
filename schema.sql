-- amusic: compositions, recordings, releases, tags. SQLite.
-- Everything up to "Playlists" is metadata: facts about the music, not opinions on
-- how to play it.
-- Each connection must also run: PRAGMA foreign_keys = ON;
-- Ids are made by the app, e.g. cmp_0VefX9kArbg1hm1w: see README.

-- A piece of music, or a part of one: opera > act > scene. No parent = a "work".
CREATE TABLE comp (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'cmp_*'),
  parent_id TEXT REFERENCES comp(id) ON DELETE CASCADE,
  position  INTEGER,                    -- order among siblings; NULL for a work
  name      TEXT NOT NULL,
  notes     TEXT,
  UNIQUE (parent_id, position),
  CHECK ((parent_id IS NULL) = (position IS NULL))
) STRICT;

-- One performance: these people, this occasion. Made of tracks.
CREATE TABLE rec (
  id    TEXT PRIMARY KEY CHECK (id GLOB 'rec_*'),
  name  TEXT NOT NULL,                  -- "Rattle / Berlin Philharmonic, 2002"
  notes TEXT
) STRICT;

-- One music file, in its place in a rec.
CREATE TABLE track (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'trk_*'),
  rec_id      TEXT NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL,
  path        TEXT NOT NULL UNIQUE      -- under the media root, in NFC: see README
              CHECK (path <> '' AND path NOT GLOB '/*'),
  mtime       INTEGER NOT NULL,         -- when the file last changed: Unix time in nanoseconds
  blake3      BLOB NOT NULL CHECK (length(blake3) = 32),  -- of the whole file
  audio_blake3 BLOB CHECK (length(audio_blake3) = 32),    -- of the audio alone; NULL if we can't read it
  chromaprint     TEXT,                 -- of the first two minutes, as AcoustID takes it
  cddb_id         TEXT,                 -- ids found in the file. Most files have none
  itunes_store_id INTEGER,
  isrc            TEXT,                 -- names the recording, so two files can share it
  title       TEXT NOT NULL,            -- as imported; evidence, not truth
  duration_ms INTEGER,
  UNIQUE (rec_id, position)
) STRICT;
CREATE INDEX track_blake3 ON track(blake3);  -- not unique: there may be two copies
CREATE INDEX track_audio_blake3 ON track(audio_blake3);

-- Everything the file says about itself. Can be made again from the file.
-- A table of its own, to keep track small.
CREATE TABLE track_probe (
  track_id TEXT PRIMARY KEY REFERENCES track(id) ON DELETE CASCADE,
  probe    BLOB NOT NULL CHECK (json_valid(probe, 8)),    -- from ffprobe. JSONB: insert with jsonb(?)
  embedded BLOB CHECK (json_valid(embedded, 8))           -- every tag in the file, also JSONB
) STRICT, WITHOUT ROWID;

-- What a track plays. Usually one row; several if the file runs through several
-- comps; none for applause. Start/end offsets would go here, if we ever want them.
CREATE TABLE track_comp (
  track_id TEXT NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  comp_id  TEXT NOT NULL REFERENCES comp(id),
  PRIMARY KEY (track_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX track_comp_comp ON track_comp(comp_id);

-- An album, single, EP or compilation: recs in order. A rec can be on several
-- releases, or none.
CREATE TABLE release (
  id    TEXT PRIMARY KEY CHECK (id GLOB 'rel_*'),
  name  TEXT NOT NULL,
  notes TEXT
) STRICT;
CREATE TABLE release_rec (
  release_id TEXT NOT NULL REFERENCES release(id) ON DELETE CASCADE,
  position   INTEGER NOT NULL,
  rec_id     TEXT NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  PRIMARY KEY (release_id, position),
  UNIQUE (rec_id, release_id)
) STRICT, WITHOUT ROWID;

-- Tagging ------------------------------------------------------------------

-- Something to say about other things: symphony, E major, live, Gustav Mahler.
CREATE TABLE tag (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'tag_*'),
  name      TEXT NOT NULL UNIQUE,
  sort_name TEXT,                       -- "Mahler, Gustav"
  notes     TEXT
) STRICT;

-- In what capacity it is said: composer, key, bpm. The rules are checked when a
-- tagging is added; changing them later doesn't recheck old ones.
CREATE TABLE attr (
  id         TEXT PRIMARY KEY CHECK (id GLOB 'atr_*'),
  name       TEXT NOT NULL UNIQUE,
  applies_to TEXT NOT NULL,             -- id prefixes: 'cmp', 'cmp,rec,rel'
  type       TEXT NOT NULL CHECK (type IN ('tag', 'text', 'number', 'date')),
  within_tag TEXT REFERENCES tag(id),   -- values must imply this tag: composer, person
  single     INTEGER NOT NULL CHECK (single IN (0, 1)),    -- one value per node?
  CHECK (within_tag IS NULL OR type = 'tag')
) STRICT;

-- node [attr] = tag or value. A node is a comp, rec, track, release or tag.
-- No attr means "is a", and it chains: a comp tagged symphony is orchestral if the
-- tag symphony is tagged orchestral.
CREATE TABLE tagging (
  node_id TEXT NOT NULL,
  attr_id TEXT REFERENCES attr(id),
  tag_id  TEXT REFERENCES tag(id),
  value   ANY,                          -- text, number, or date: 1970, 1970-03, 1970-03-26
  CHECK ((tag_id IS NULL) <> (value IS NULL)),
  CHECK (attr_id IS NOT NULL OR tag_id IS NOT NULL),
  UNIQUE (node_id, attr_id, value)
) STRICT;
-- Don't add an index that starts with attr_id: SQLite picks it when it shouldn't.
CREATE INDEX tagging_tag ON tagging(tag_id, attr_id, node_id);

-- "up" below is a tag and all it implies. It starts from the tags at hand, so its
-- cost doesn't grow with the vocabulary.
CREATE TRIGGER tagging_insert BEFORE INSERT ON tagging BEGIN
  SELECT RAISE(ABORT, 'tagging: no such node') WHERE NOT EXISTS (
    SELECT 1 FROM comp WHERE id = NEW.node_id UNION ALL SELECT 1 FROM rec WHERE id = NEW.node_id UNION ALL
    SELECT 1 FROM track WHERE id = NEW.node_id UNION ALL SELECT 1 FROM release WHERE id = NEW.node_id UNION ALL
    SELECT 1 FROM tag WHERE id = NEW.node_id);
  SELECT RAISE(ABORT, 'tagging: attr does not apply to this kind of node')
    FROM attr WHERE id = NEW.attr_id AND NOT instr(applies_to, substr(NEW.node_id, 1, 3));
  SELECT RAISE(ABORT, 'tagging: wrong type of value for attr')
    FROM attr WHERE id = NEW.attr_id AND NOT CASE type
      WHEN 'tag'    THEN NEW.tag_id IS NOT NULL
      WHEN 'number' THEN typeof(NEW.value) IN ('integer', 'real')
      WHEN 'text'   THEN typeof(NEW.value) = 'text'
      WHEN 'date'   THEN typeof(NEW.value) = 'text' AND length(NEW.value) IN (4, 7, 10)
        AND date(substr(NEW.value || '-01-01', 1, 10)) IS substr(NEW.value || '-01-01', 1, 10) END;
  SELECT RAISE(ABORT, 'tagging: attr does not accept this tag')
    FROM attr WHERE id = NEW.attr_id AND within_tag NOT IN (
    WITH RECURSIVE up(id) AS (
      SELECT NEW.tag_id
      UNION SELECT g.tag_id FROM up JOIN tagging g ON g.node_id = up.id AND g.attr_id IS NULL
    ) SELECT id FROM up);
  SELECT RAISE(ABORT, 'tagging: a tag cannot imply itself')
   WHERE NEW.attr_id IS NULL AND NEW.node_id IN (
    WITH RECURSIVE up(id) AS (
      SELECT NEW.tag_id
      UNION SELECT g.tag_id FROM up JOIN tagging g ON g.node_id = up.id AND g.attr_id IS NULL
    ) SELECT id FROM up);
  -- Keep only the most specific tag: refuse a broader one, replace it with a narrower.
  SELECT RAISE(ABORT, 'tagging: already tagged with this, or with a tag that implies it')
   WHERE NEW.tag_id IN (
    WITH RECURSIVE up(id) AS (
      SELECT tag_id FROM tagging WHERE node_id = NEW.node_id AND attr_id IS NEW.attr_id
      UNION SELECT g.tag_id FROM up JOIN tagging g ON g.node_id = up.id AND g.attr_id IS NULL
    ) SELECT id FROM up);
  DELETE FROM tagging WHERE node_id = NEW.node_id AND attr_id IS NEW.attr_id AND tag_id IN (
    WITH RECURSIVE up(id) AS (
      SELECT NEW.tag_id
      UNION SELECT g.tag_id FROM up JOIN tagging g ON g.node_id = up.id AND g.attr_id IS NULL
    ) SELECT id FROM up);
  SELECT RAISE(ABORT, 'tagging: attr takes a single value')
    FROM attr a JOIN tagging g ON g.attr_id = a.id
   WHERE a.id = NEW.attr_id AND a.single AND g.node_id = NEW.node_id;
END;
CREATE TRIGGER tagging_update BEFORE UPDATE ON tagging BEGIN
  SELECT RAISE(ABORT, 'tagging: delete and insert instead');
END;

-- node_id can't be a foreign key, so clean up by hand.
CREATE TRIGGER comp_delete    AFTER DELETE ON comp    BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER rec_delete     AFTER DELETE ON rec     BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER track_delete   AFTER DELETE ON track   BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER release_delete AFTER DELETE ON release BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER tag_delete     AFTER DELETE ON tag     BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;

-- Playlists ----------------------------------------------------------------

-- A stored query, not a list of tracks. See README for the format.
CREATE TABLE playlist (
  id    TEXT PRIMARY KEY CHECK (id GLOB 'ply_*'),
  name  TEXT NOT NULL,
  query TEXT NOT NULL CHECK (json_valid(query))
) STRICT;
