-- Attributes are now told apart by a slug. The app defines the built-in ones, such as composer, in
-- attr.rs, and only the library's own are here. Their slugs begin with an underscore, so that the two
-- never clash.
--
-- There are no more triggers: what a CHECK can't say, `validate` does, in the repos. Nothing else may
-- write to a library.

DROP TRIGGER tag_implies_insert;
DROP TRIGGER tag_implies_update;
DROP TRIGGER comp_delete;
DROP TRIGGER rec_delete;
DROP TRIGGER track_delete;
DROP TRIGGER release_delete;
DROP TRIGGER tag_delete;

CREATE TEMP TABLE old_attr AS SELECT rowid AS n, * FROM attr;
CREATE TEMP TABLE old_tagging AS
  SELECT g.rowid AS n, g.node_id, g.tag_id, g.value, g.note,
         CASE a.name
           WHEN 'composer' THEN 'composer'
           WHEN 'mbid' THEN CASE substr(g.node_id, 1, 3)
             WHEN 'cmp' THEN 'eid_mb_work'
             WHEN 'trk' THEN 'eid_mb_recording'
             WHEN 'rel' THEN 'eid_mb_release'
             WHEN 'tag' THEN 'eid_mb_artist' END
           ELSE '_' || a.name END AS attr
    FROM tagging g LEFT JOIN attr a ON a.id = g.attr_id;
DROP TABLE tagging;
DROP TABLE attr;

-- In what capacity a tag is said, or what a value means: _conductor, _opus_no, _recorded.
CREATE TABLE attr (
  slug           TEXT PRIMARY KEY       -- never changes
                 CHECK (slug GLOB '_[a-z]*' AND slug NOT GLOB '*[^a-z0-9_]*'),
  name           TEXT NOT NULL CHECK (name <> ''),        -- for people: "Opus number"
  kind           TEXT NOT NULL CHECK (kind IN ('tag', 'text', 'number', 'date')),  -- never changes
  applies_to     TEXT NOT NULL          -- JSON: ["comp", "rec", "track", "release", "tag"]
                 CHECK (json_type(applies_to) = 'array'),
  tag_kinds      TEXT                   -- which kinds of tag it takes: ["person", "group"]. NULL for any
                 CHECK (json_type(tag_kinds) = 'array'),
  single         INTEGER NOT NULL CHECK (single IN (0, 1)),       -- one per node?
  searchable     INTEGER NOT NULL CHECK (searchable IN (0, 1)),   -- does a search look in it?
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
  ('_arranger',   'Arranger',       'tag',  '["comp"]',    '["person", "group"]', 0, 1, NULL, NULL, NULL),
  ('_librettist', 'Librettist',     'tag',  '["comp"]',    '["person", "group"]', 0, 1, NULL, NULL, NULL),
  ('_composed',   'Composed',       'date', '["comp"]',    NULL, 1, 0, NULL, NULL, '{"format": "{}", "sort": 1}'),
  ('_nickname',   'Nickname',       'text', '["comp"]',    NULL, 0, 1, NULL, NULL, NULL),
  ('_opus_no',    'Opus number',    'text', '["comp"]',    NULL, 0, 1, 'Op. {}', NULL, NULL),
  ('_catalog_no', 'Catalog number', 'text', '["comp"]',    NULL, 0, 1, NULL, NULL, NULL),
  ('_conductor',  'Conductor',      'tag',  '["rec"]',     '["person", "group"]', 0, 1, NULL, NULL, NULL),
  ('_soloist',    'Soloist',        'tag',  '["rec"]',     '["person", "group"]', 0, 1, NULL, NULL, NULL),
  ('_recorded',   'Recorded',       'date', '["rec"]',     NULL, 1, 0, NULL, NULL, '{"format": "{}", "sort": 0}'),
  ('_artist',     'Artist',         'tag',  '["release"]', '["person", "group"]', 0, 1, NULL, NULL, '{"format": "{}", "sort": 0}'),
  ('_released',   'Released',       'date', '["release"]', NULL, 1, 0, NULL, NULL, '{"format": "{}", "sort": 1}'),
  ('_born',       'Born',           'date', '["tag"]',     NULL, 1, 0, NULL, NULL, NULL);

INSERT INTO attr
  SELECT '_' || name, name, kind,
         '["' || replace(replace(replace(replace(applies_to, 'cmp', 'comp'), 'trk', 'track'), 'rel', 'release'),
                         ',', '","') || '"]',
         '["' || replace(tag_kinds, ',', '","') || '"]', single, 0, NULL, NULL, NULL
    FROM old_attr
   WHERE name NOT IN ('composer', 'mbid') AND '_' || name NOT IN (SELECT slug FROM attr) ORDER BY n;

-- node [attr] = tag or value. A node is a comp, rec, track, release or tag.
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
INSERT INTO tagging (node_id, attr, tag_id, value, note)
  SELECT node_id, attr, tag_id, value, note FROM old_tagging ORDER BY n;
-- Don't add an index that starts with attr: SQLite picks it when it shouldn't.
CREATE INDEX tagging_tag ON tagging(tag_id, attr, node_id);

DROP TABLE old_attr;
DROP TABLE old_tagging;
