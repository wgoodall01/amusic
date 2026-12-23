-- amusic: compositions, recordings, tags. SQLite.
-- Each connection must also run: PRAGMA foreign_keys = ON;

-- A piece of music, or a part of one: opera > act > scene. No parent = a "work".
CREATE TABLE comp (
  id        INTEGER PRIMARY KEY,
  parent_id INTEGER REFERENCES comp(id) ON DELETE CASCADE,
  position  INTEGER,                    -- order among siblings; NULL for a work
  name      TEXT NOT NULL,
  notes     TEXT,
  UNIQUE (parent_id, position),
  CHECK ((parent_id IS NULL) = (position IS NULL))
) STRICT;

-- One performance: these people, this occasion. Made of tracks.
CREATE TABLE rec (
  id    INTEGER PRIMARY KEY,
  name  TEXT NOT NULL,                  -- "Rattle / Berlin Philharmonic, 2002"
  notes TEXT
) STRICT;

-- One music file, in its place in a rec.
CREATE TABLE track (
  id          INTEGER PRIMARY KEY,
  rec_id      INTEGER NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL,
  path        TEXT NOT NULL UNIQUE,
  title       TEXT NOT NULL,            -- as imported; evidence, not truth
  duration_ms INTEGER,
  UNIQUE (rec_id, position)
) STRICT;

-- What a track plays. Usually one row; several if the file runs through several
-- comps; none for applause. Start/end offsets would go here, if we ever want them.
CREATE TABLE track_comp (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  comp_id  INTEGER NOT NULL REFERENCES comp(id),
  PRIMARY KEY (track_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX track_comp_comp ON track_comp(comp_id);

-- All other metadata, people included: composer=Gustav Mahler, form=symphony,
-- key=E minor, composed=1902, violin=Gidon Kremer, performance=live.
CREATE TABLE tag (
  id         INTEGER PRIMARY KEY,
  key        TEXT NOT NULL CHECK (key NOT IN ('comp', 'rec')),  -- see track_fact
  value      TEXT NOT NULL,
  sort_value TEXT,                      -- "Mahler, Gustav"
  UNIQUE (key, value)
) STRICT;

CREATE TABLE comp_tag (
  comp_id INTEGER NOT NULL REFERENCES comp(id) ON DELETE CASCADE,
  tag_id  INTEGER NOT NULL REFERENCES tag(id),
  PRIMARY KEY (comp_id, tag_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX comp_tag_tag ON comp_tag(tag_id);

CREATE TABLE rec_tag (
  rec_id INTEGER NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tag(id),
  PRIMARY KEY (rec_id, tag_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX rec_tag_tag ON rec_tag(tag_id);

-- Querying ------------------------------------------------------------------

-- Every comp paired with itself and each comp above it.
CREATE VIEW comp_within(comp_id, ancestor_id) AS
WITH RECURSIVE up(comp_id, ancestor_id) AS (
  SELECT id, id FROM comp
  UNION
  SELECT up.comp_id, c.parent_id FROM up JOIN comp c ON c.id = up.ancestor_id
  WHERE c.parent_id IS NOT NULL
)
SELECT comp_id, ancestor_id FROM up;

-- The comps a track involves: those it plays, all they contain, all that contain them.
CREATE VIEW track_involves(track_id, comp_id) AS
SELECT tc.track_id, w.ancestor_id FROM track_comp tc JOIN comp_within w ON w.comp_id = tc.comp_id
UNION
SELECT tc.track_id, w.comp_id FROM track_comp tc JOIN comp_within w ON w.ancestor_id = tc.comp_id;

-- Everything searchable about a track: tags and names of its comps and its rec.
CREATE VIEW track_fact(track_id, key, value) AS
SELECT i.track_id, g.key, g.value
  FROM track_involves i JOIN comp_tag ct ON ct.comp_id = i.comp_id JOIN tag g ON g.id = ct.tag_id
UNION
SELECT t.id, g.key, g.value
  FROM track t JOIN rec_tag rt ON rt.rec_id = t.rec_id JOIN tag g ON g.id = rt.tag_id
UNION
SELECT i.track_id, 'comp', c.name FROM track_involves i JOIN comp c ON c.id = i.comp_id
UNION
SELECT t.id, 'rec', r.name FROM track t JOIN rec r ON r.id = t.rec_id;

-- Every track in listening order: composer, year composed, work, rec, position.
-- A rec stays together, filed under the first work it plays.
CREATE VIEW playlist(seq, track_id, rec_id, work_id) AS
WITH opening AS (
  SELECT t.rec_id, tc.comp_id,
         row_number() OVER (PARTITION BY t.rec_id ORDER BY t.position, tc.position) AS n
  FROM track t JOIN track_comp tc ON tc.track_id = t.id
), filed AS (
  SELECT o.rec_id, w.id AS work_id, w.name AS work,
         (SELECT min(coalesce(g.sort_value, g.value)) FROM comp_tag ct JOIN tag g ON g.id = ct.tag_id
           WHERE ct.comp_id = w.id AND g.key = 'composer') AS composer,
         (SELECT min(CAST(g.value AS INTEGER)) FROM comp_tag ct JOIN tag g ON g.id = ct.tag_id
           WHERE ct.comp_id = w.id AND g.key = 'composed') AS composed
  FROM opening o
  JOIN comp_within cw ON cw.comp_id = o.comp_id
  CROSS JOIN comp w ON w.id = cw.ancestor_id AND w.parent_id IS NULL  -- CROSS pins the join order; ~25x faster
  WHERE o.n = 1
)
SELECT row_number() OVER (ORDER BY f.composer NULLS LAST, f.composed NULLS LAST, f.work, f.work_id,
                                   r.name, r.id, t.position),
       t.id, r.id, f.work_id
FROM track t JOIN rec r ON r.id = t.rec_id LEFT JOIN filed f ON f.rec_id = r.id;
