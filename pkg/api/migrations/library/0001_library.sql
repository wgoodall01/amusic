-- One library: works, recordings, files and tags. Each library is a file like this one.
-- Everything up to "Playlists" is metadata: facts about the music, not opinions on how to play it.
-- Ids are the app's, as in amusic.db. A fork keeps them, so they're only unique within a library.
-- Times are UTC, as 2026-12-25 16:29:44.464588
--
-- There are no triggers: what a CHECK can't say, `validate` does, in the repos. Nothing else may write to
-- a library.

-- "amu", and then the version of the format. It tells our files from any others.
PRAGMA application_id = 0x616D7501;

-- The library itself. Its id is the name of the file, and only that, so that a copy is another library.
CREATE TABLE library (
  id          INTEGER PRIMARY KEY CHECK (id = 1),          -- there's one row
  name        TEXT NOT NULL CHECK (name <> ''),
  created_at  TEXT NOT NULL,
  forked_from TEXT CHECK (forked_from GLOB 'lib_*')        -- it may be gone. NULL if it isn't a fork
) STRICT;

-- A piece of music, or a part of one: opera > act > scene. No parent = a whole work.
CREATE TABLE work (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'wrk_*'),
  parent_id TEXT REFERENCES work(id) ON DELETE CASCADE,
  position  INTEGER,                    -- order among siblings; NULL for a whole work
  name      TEXT NOT NULL,
  notes     TEXT,
  UNIQUE (parent_id, position),
  CHECK ((parent_id IS NULL) = (position IS NULL))
) STRICT;

-- Something recorded: an album, a set, a part of one, or a single track. A tree, like work.
CREATE TABLE rec (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'rec_*'),
  parent_id TEXT REFERENCES rec(id) ON DELETE CASCADE,
  position  INTEGER,                    -- order among siblings; NULL at the top
  name      TEXT,                       -- "Revolver". Optional below the top
  notes     TEXT,
  asset_id  TEXT REFERENCES asset(id),  -- its file. A rec with one is a track, and has no children
                                        -- below the top, one with neither is a track that's missing
  UNIQUE (parent_id, position),
  CHECK ((parent_id IS NULL) = (position IS NULL)),
  CHECK (parent_id IS NOT NULL OR name IS NOT NULL)
) STRICT;
CREATE INDEX rec_asset ON rec(asset_id);

-- What a track plays, in order. From a leaf to a leaf. Several rows if the file runs
-- through several works; none for applause.
CREATE TABLE rec_work (
  rec_id   TEXT NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  work_id  TEXT NOT NULL REFERENCES work(id),
  PRIMARY KEY (rec_id, position),
  UNIQUE (rec_id, work_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX rec_work_work ON rec_work(work_id);

-- One media file. Several tracks can share it.
CREATE TABLE asset (
  id          TEXT PRIMARY KEY CHECK (id GLOB 'ast_*'),
  path        TEXT NOT NULL UNIQUE      -- under the media root, in NFC
              CHECK (path <> '' AND path NOT GLOB '/*'),
  mtime       INTEGER NOT NULL,         -- when the file last changed: Unix time in nanoseconds
  blake3      BLOB CHECK (length(blake3) = 32),           -- of the whole file; NULL if not hashed yet
  audio_blake3 BLOB CHECK (length(audio_blake3) = 32),    -- of the audio alone
  chromaprint     TEXT,                 -- of the first two minutes, as AcoustID takes it
  cddb_id         TEXT,                 -- ids found in the file. Most files have none
  itunes_store_id INTEGER,
  isrc            TEXT,                 -- names the recording, so two files can share it
  title       TEXT NOT NULL,            -- as imported; evidence, not truth
  duration_ms INTEGER
) STRICT;
CREATE INDEX asset_blake3 ON asset(blake3);  -- not unique: there may be two copies
CREATE INDEX asset_audio_blake3 ON asset(audio_blake3);

-- Everything the file says about itself. Can be made again from the file.
-- A table of its own, to keep asset small.
CREATE TABLE asset_probe (
  asset_id TEXT PRIMARY KEY REFERENCES asset(id) ON DELETE CASCADE,
  probe    BLOB NOT NULL CHECK (json_valid(probe, 8))     -- from ffprobe. JSONB: insert with jsonb(?)
) STRICT, WITHOUT ROWID;

-- Tagging ------------------------------------------------------------------

-- Something to say about other things: Symphony, E Major, Live, Gustav Mahler. A variant is a way in which
-- a recording differs from the usual one of a work: Live, Remix, Cover.
-- Names are in title case, but people and groups are written as they write themselves: eden ahbez.
CREATE TABLE tag (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'tag_*'),
  kind      TEXT CHECK (kind IN ('person', 'group', 'genre', 'type', 'period', 'key', 'instrument',
                                          'variant')),
                                        -- what it is. NULL for all the rest: Christmas, Album
  name      TEXT NOT NULL,
  sort_name TEXT,                       -- "Mahler, Gustav"
  inheritable INTEGER NOT NULL CHECK (inheritable IN (0, 1)),
                                        -- without an attr, does it hold for what's inside too?
  notes     TEXT
) STRICT;
CREATE UNIQUE INDEX tag_name ON tag(name, coalesce(kind, ''));  -- Classical is a genre and a period

-- Whatever is tagged Symphony is Classical too. This chains.
CREATE TABLE tag_implies (
  tag_id     TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  implies_id TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  PRIMARY KEY (tag_id, implies_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX tag_implies_implies ON tag_implies(implies_id);

-- In what capacity a tag is said, or what a value means: _conductor, _opus_no, _recorded. They're told
-- apart by a slug. The app defines the built-in ones, such as composer, in attr.rs, and only the
-- library's own are here. Their slugs begin with an underscore, so that the two never clash.
CREATE TABLE attr (
  slug           TEXT PRIMARY KEY       -- never changes
                 CHECK (slug GLOB '_[a-z]*' AND slug NOT GLOB '*[^a-z0-9_]*'),
  name           TEXT NOT NULL CHECK (name <> ''),        -- for people: "Opus number"
  kind           TEXT NOT NULL CHECK (kind IN ('tag', 'text', 'number', 'date')),  -- never changes
  applies_to     TEXT NOT NULL          -- JSON: ["work", "rec", "tag"]
                 CHECK (json_type(applies_to) = 'array'),
  tag_kinds      TEXT                   -- which kinds of tag it takes: ["person", "group"]. NULL for any
                 CHECK (json_type(tag_kinds) = 'array'),
  single         INTEGER NOT NULL CHECK (single IN (0, 1)),       -- one per node?
  searchable     INTEGER NOT NULL CHECK (searchable IN (0, 1)),   -- does a search look in it?
  inheritable    INTEGER NOT NULL CHECK (inheritable IN (0, 1)),
                                        -- does it hold for what's inside too? Decides for the tag in it as well
  -- In these, {} is the value
  display_format TEXT CHECK (instr(display_format, '{}')),        -- "Op. {}"
  url_format     TEXT CHECK (instr(url_format, '{}')),            -- makes it a link
  list_format    TEXT                   -- {"format": "{}", "sort": 0}. NULL if lists don't show it
                 CHECK (json_type(list_format) = 'object'),
  CHECK (tag_kinds IS NULL OR kind = 'tag'),
  CHECK (kind <> 'tag' OR (display_format IS NULL AND url_format IS NULL))
) STRICT;

-- What a library starts with. They're like any others from then on.
INSERT INTO attr VALUES
  ('_arranger',   'Arranger',       'tag',  '["work"]',    '["person", "group"]', 0, 1, 1, NULL, NULL, NULL),
  ('_librettist', 'Librettist',     'tag',  '["work"]',    '["person", "group"]', 0, 1, 1, NULL, NULL, NULL),
  ('_composed',   'Composed',       'date', '["work"]',    NULL, 1, 0, 1, NULL, NULL, '{"format": "{}", "sort": 1}'),
  ('_nickname',   'Nickname',       'text', '["work"]',    NULL, 0, 1, 0, NULL, NULL, NULL),
  ('_opus_no',    'Opus number',    'text', '["work"]',    NULL, 0, 1, 0, 'Op. {}', NULL, NULL),
  ('_catalog_no', 'Catalog number', 'text', '["work"]',    NULL, 0, 1, 0, NULL, NULL, NULL),
  ('_conductor',  'Conductor',      'tag',  '["rec"]',     '["person", "group"]', 0, 1, 1, NULL, NULL, NULL),
  ('_soloist',    'Soloist',        'tag',  '["rec"]',     '["person", "group"]', 0, 1, 1, NULL, NULL, NULL),
  ('_vocalist',   'Vocalist',       'tag',  '["rec"]',     '["person", "group"]', 0, 1, 1, NULL, NULL, NULL),
  ('_performer',  'Performer',      'tag',  '["rec"]',     '["person", "group"]', 0, 1, 1, NULL, NULL, NULL),
  ('_recorded',   'Recorded',       'date', '["rec"]',     NULL, 1, 0, 1, NULL, NULL, '{"format": "{}", "sort": 2}'),
  ('_album_artist', 'Album artist', 'tag',  '["rec"]',     '["person", "group"]', 0, 1, 0, NULL, NULL, '{"format": "{}", "sort": 0}'),
  ('_released',   'Released',       'date', '["rec"]',     NULL, 1, 0, 1, NULL, NULL, '{"format": "{}", "sort": 1}'),
  ('_born',       'Born',           'date', '["tag"]',     NULL, 1, 0, 0, NULL, NULL, NULL);

-- node [attr] = tag or value. A node is a work, rec or tag.
-- No attr means the tag is simply true of the node. On a tag, that says something
-- about the tag alone, not about what is tagged with it: for that, see tag_implies.
-- Of a tag and another that it implies, a node has only the narrower.
CREATE TABLE tagging (
  node_id     TEXT NOT NULL,
  attr        TEXT,                     -- the slug
  custom_attr TEXT GENERATED ALWAYS AS (CASE WHEN attr GLOB '_*' THEN attr END) REFERENCES attr(slug),
  tag_id      TEXT REFERENCES tag(id),
  value       ANY,                      -- text, number, or date: 1970, 1970-03, 1970-03-26
  note        TEXT,                     -- for people to read: "piano". Almost always NULL
  CHECK ((tag_id IS NULL) <> (value IS NULL)),
  CHECK (attr IS NOT NULL OR tag_id IS NOT NULL),
  UNIQUE (node_id, attr, value)
) STRICT;
-- Don't add an index that starts with attr: SQLite picks it when it shouldn't.
CREATE INDEX tagging_tag ON tagging(tag_id, attr, node_id);

-- Playlists ----------------------------------------------------------------

-- A stored query, not a list of tracks. The format is in prototype/README.md.
CREATE TABLE playlist (
  id    TEXT PRIMARY KEY CHECK (id GLOB 'ply_*'),
  name  TEXT NOT NULL,
  query TEXT NOT NULL CHECK (json_valid(query))
) STRICT;
