-- amusic: compositions, recordings, tags. SQLite.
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
  path        TEXT NOT NULL UNIQUE,
  title       TEXT NOT NULL,            -- as imported; evidence, not truth
  duration_ms INTEGER,
  UNIQUE (rec_id, position)
) STRICT;

-- What a track plays. Usually one row; several if the file runs through several
-- comps; none for applause. Start/end offsets would go here, if we ever want them.
CREATE TABLE track_comp (
  track_id TEXT NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  comp_id  TEXT NOT NULL REFERENCES comp(id),
  PRIMARY KEY (track_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX track_comp_comp ON track_comp(comp_id);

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
  name       TEXT NOT NULL UNIQUE CHECK (name <> 'name'),  -- see node_fact
  applies_to TEXT NOT NULL,             -- id prefixes: 'cmp', 'cmp,rec'
  type       TEXT NOT NULL CHECK (type IN ('tag', 'text', 'number')),
  within_tag TEXT REFERENCES tag(id),   -- values must imply this tag: composer, person
  single     INTEGER NOT NULL CHECK (single IN (0, 1)),    -- one value per node?
  CHECK (within_tag IS NULL OR type = 'tag')
) STRICT;

-- node [attr] = tag or value. A node is a comp, rec, track or tag.
-- No attr means "is a", and it chains: a comp tagged symphony is orchestral if the
-- tag symphony is tagged orchestral.
CREATE TABLE tagging (
  node_id TEXT NOT NULL,
  attr_id TEXT REFERENCES attr(id),
  tag_id  TEXT REFERENCES tag(id),
  value   ANY,                          -- text or number
  CHECK ((tag_id IS NULL) <> (value IS NULL)),
  CHECK (attr_id IS NOT NULL OR tag_id IS NOT NULL),
  UNIQUE (node_id, attr_id, value)
) STRICT;
CREATE INDEX tagging_tag ON tagging(tag_id);

CREATE VIEW node(id, name) AS
SELECT id, name FROM comp UNION ALL SELECT id, name FROM rec UNION ALL
SELECT id, title FROM track UNION ALL SELECT id, name FROM tag;

-- Every tag paired with itself and each tag it implies.
CREATE VIEW tag_implies(tag_id, implied_id) AS
WITH RECURSIVE up(tag_id, implied_id) AS (
  SELECT id, id FROM tag
  UNION
  SELECT up.tag_id, g.tag_id FROM up JOIN tagging g ON g.node_id = up.implied_id
  WHERE g.attr_id IS NULL
)
SELECT tag_id, implied_id FROM up;

CREATE TRIGGER tagging_insert BEFORE INSERT ON tagging BEGIN
  SELECT RAISE(ABORT, 'tagging: no such node')
   WHERE NOT EXISTS (SELECT 1 FROM node WHERE id = NEW.node_id);
  SELECT RAISE(ABORT, 'tagging: attr does not apply to this kind of node')
    FROM attr WHERE id = NEW.attr_id AND NOT instr(applies_to, substr(NEW.node_id, 1, 3));
  SELECT RAISE(ABORT, 'tagging: wrong type of value for attr')
    FROM attr WHERE id = NEW.attr_id AND type <> CASE
      WHEN NEW.tag_id IS NOT NULL THEN 'tag' WHEN typeof(NEW.value) = 'text' THEN 'text'
      WHEN typeof(NEW.value) IN ('integer', 'real') THEN 'number' ELSE '' END;
  SELECT RAISE(ABORT, 'tagging: attr does not accept this tag')
    FROM attr WHERE id = NEW.attr_id AND within_tag IS NOT NULL AND NOT EXISTS
     (SELECT 1 FROM tag_implies WHERE tag_id = NEW.tag_id AND implied_id = within_tag);
  SELECT RAISE(ABORT, 'tagging: a tag cannot imply itself')
   WHERE NEW.attr_id IS NULL AND EXISTS
     (SELECT 1 FROM tag_implies WHERE tag_id = NEW.tag_id AND implied_id = NEW.node_id);
  -- Keep only the most specific tag: refuse a broader one, replace it with a narrower.
  SELECT RAISE(ABORT, 'tagging: already tagged with this, or with a tag that implies it')
    FROM tagging g JOIN tag_implies i ON i.tag_id = g.tag_id
   WHERE g.node_id = NEW.node_id AND g.attr_id IS NEW.attr_id AND i.implied_id = NEW.tag_id;
  DELETE FROM tagging WHERE node_id = NEW.node_id AND attr_id IS NEW.attr_id
     AND tag_id IN (SELECT implied_id FROM tag_implies WHERE tag_id = NEW.tag_id);
  SELECT RAISE(ABORT, 'tagging: attr takes a single value')
    FROM attr a JOIN tagging g ON g.attr_id = a.id
   WHERE a.id = NEW.attr_id AND a.single AND g.node_id = NEW.node_id;
END;
CREATE TRIGGER tagging_update BEFORE UPDATE ON tagging BEGIN
  SELECT RAISE(ABORT, 'tagging: delete and insert instead');
END;

-- node_id can't be a foreign key, so clean up by hand.
CREATE TRIGGER comp_delete  AFTER DELETE ON comp  BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER rec_delete   AFTER DELETE ON rec   BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER track_delete AFTER DELETE ON track BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;
CREATE TRIGGER tag_delete   AFTER DELETE ON tag   BEGIN DELETE FROM tagging WHERE node_id = OLD.id; END;

-- Querying -----------------------------------------------------------------

-- Every comp paired with itself and each comp above it.
CREATE VIEW comp_within(comp_id, ancestor_id) AS
WITH RECURSIVE up(comp_id, ancestor_id) AS (
  SELECT id, id FROM comp
  UNION
  SELECT up.comp_id, c.parent_id FROM up JOIN comp c ON c.id = up.ancestor_id
  WHERE c.parent_id IS NOT NULL
)
SELECT comp_id, ancestor_id FROM up;

-- The facts of a node itself. attr is NULL for a plain tag, and 'name' for the
-- node's name. value is a tag's name, implied tags included, or a literal.
CREATE VIEW node_fact(node_id, attr, value) AS
SELECT g.node_id, a.name, +t.name  -- the + avoids a bad index choice for value > 1960
  FROM tagging g JOIN tag_implies i ON i.tag_id = g.tag_id JOIN tag t ON t.id = i.implied_id
  LEFT JOIN attr a ON a.id = g.attr_id
UNION ALL
SELECT g.node_id, a.name, g.value FROM tagging g JOIN attr a ON a.id = g.attr_id
 WHERE g.value IS NOT NULL
UNION ALL
SELECT id, 'name', name FROM node;

-- A comp has its own facts and those of every comp above it.
CREATE VIEW comp_fact(comp_id, attr, value) AS
SELECT w.comp_id, f.attr, f.value FROM comp_within w JOIN node_fact f ON f.node_id = w.ancestor_id;

-- A track has its own facts and those of its rec. Not those of the comps it plays.
CREATE VIEW track_fact(track_id, attr, value) AS
SELECT t.id, f.attr, f.value FROM track t JOIN node_fact f ON f.node_id = t.id
UNION ALL
SELECT t.id, f.attr, f.value FROM track t JOIN node_fact f ON f.node_id = t.rec_id;

-- The comps heard on a track: those it plays, and everything they contain.
CREATE VIEW track_plays(track_id, comp_id) AS
SELECT DISTINCT tc.track_id, w.comp_id
  FROM track_comp tc JOIN comp_within w ON w.ancestor_id = tc.comp_id;

-- Every track in listening order: composer, the work's year, work, rec, position.
-- A rec stays together, filed under the first work it plays.
CREATE VIEW playlist(seq, track_id, rec_id, work_id) AS
WITH opening AS (
  SELECT t.rec_id, tc.comp_id,
         row_number() OVER (PARTITION BY t.rec_id ORDER BY t.position, tc.position) AS n
  FROM track t JOIN track_comp tc ON tc.track_id = t.id
), filed AS (
  SELECT o.rec_id, w.id AS work_id, w.name AS work,
         (SELECT min(coalesce(t.sort_name, t.name))
            FROM tagging g JOIN attr a ON a.id = g.attr_id JOIN tag t ON t.id = g.tag_id
           WHERE g.node_id = w.id AND a.name = 'composer') AS composer,
         (SELECT min(g.value) FROM tagging g JOIN attr a ON a.id = g.attr_id
           WHERE g.node_id = w.id AND a.name = 'year') AS year
  FROM opening o
  JOIN comp_within cw ON cw.comp_id = o.comp_id
  CROSS JOIN comp w ON w.id = cw.ancestor_id AND w.parent_id IS NULL  -- CROSS pins the join order; much faster
  WHERE o.n = 1
)
SELECT row_number() OVER (ORDER BY f.composer NULLS LAST, f.year NULLS LAST, f.work, f.work_id,
                                   r.name, r.id, t.position),
       t.id, r.id, f.work_id
FROM track t JOIN rec r ON r.id = t.rec_id LEFT JOIN filed f ON f.rec_id = r.id;
