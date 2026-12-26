-- The songs we design the tag vocabulary against. Run after itunes.py, which replaces the database:
--     duckdb data/itunes.duckdb < prototype/subset.sql
-- A song can be in more than one pick. No video, for now.
CREATE OR REPLACE TABLE subset AS
SELECT p.area, p.pick, s.id AS song_id
FROM song s LEFT JOIN album a ON a.id = s.album_id
JOIN (VALUES
  ('opera',     'Wagner, all audio'),
  ('opera',     'Liszt, Wagner transcriptions'),
  ('opera',     'Strauss, Ariadne auf Naxos'),
  ('opera',     'Strauss, Salome x2'),
  ('classical', 'Messiaen, all'),
  ('classical', 'Kreisleriana x3'),
  ('classical', 'Verklärte Nacht x3'),
  ('classical', 'Elgar 3 sketches'),
  ('classical', 'Nikolayeva plays Bach'),
  ('classical', 'Janáček, Pohádka'),
  ('jazz',      'Louis Armstrong'),
  ('jazz',      'Rattle, The Jazz Album'),
  ('jazz',      'Swingle Singers, Bach Hits Back'),
  ('pop',       'Beatles, 1962-1966'),
  ('pop',       'Beatles, Revolver'),
  ('pop',       'Sam Cooke'),
  ('pop',       'The Firm'),
  ('songs',     'Summertime'),
  ('songs',     'Silent Night'),
  ('songs',     'Body and Soul')
) p(area, pick) ON CASE p.pick
  WHEN 'Wagner, all audio'                     THEN s.composer = 'Wagner'
  WHEN 'Liszt, Wagner transcriptions'    THEN s.composer = 'Liszt' AND (s.name LIKE 'Liszt/Wagner%' OR s.name LIKE '%Tristan & Isolde%' OR s.name LIKE '%from Parsifal%')
  WHEN 'Strauss, Ariadne auf Naxos'      THEN a.name = 'Strauss: Ariadne auf Naxos, Op.60'
  WHEN 'Strauss, Salome x2'              THEN a.name IN ('Strauss: Salome (Karajan)', 'Strauss, Salome (von Dohnányi)')
  WHEN 'Messiaen, all'                   THEN s.composer = 'Messiaen'
  WHEN 'Kreisleriana x3'                 THEN s.name LIKE 'Kreisleriana%'
  WHEN 'Verklärte Nacht x3'              THEN s.name LIKE 'Verklarte Nacht%'
  WHEN 'Elgar 3 sketches'                THEN a.name = 'Elgar: The sketches for Symphony No. 3'  -- the other copy is "Elgar, Sketches"
  WHEN 'Nikolayeva plays Bach'           THEN a.name = 'Tatiana Nikolayeva Plays Bach Piano Music'
  WHEN 'Janáček, Pohádka'                THEN s.name LIKE 'Pohadka%'
  WHEN 'Louis Armstrong'                 THEN a.name = 'Louis Armstrong'
  WHEN 'Rattle, The Jazz Album'          THEN a.name = 'The Jazz Album'
  WHEN 'Swingle Singers, Bach Hits Back' THEN a.name = 'Bach Hits Back'
  WHEN 'Beatles, 1962-1966'              THEN a.name = '1962-1966'
  WHEN 'Beatles, Revolver'               THEN a.name = 'Revolver'
  WHEN 'Sam Cooke'                       THEN a.name = 'The Best Of Sam Cooke'
  WHEN 'The Firm'                        THEN a.name = 'The Firm'
  WHEN 'Summertime'                      THEN s.name ILIKE 'Summertime%' AND s.name NOT ILIKE 'Summertime Blues%'
  WHEN 'Silent Night'                    THEN s.name ILIKE 'Silent Night%'
  WHEN 'Body and Soul'                   THEN s.name ILIKE 'Body and Soul%'
END
WHERE NOT (s.has_video OR s.movie OR s.tv_show OR s.music_video);
