-- The songs we design the tag vocabulary against. Run after itunes.py, which replaces the database:
--     duckdb data/itunes.duckdb < prototype/subset.sql
-- A song can be in more than one pick. No video, for now.
CREATE OR REPLACE TABLE subset AS
SELECT p.area, p.pick, s.id AS song_id
FROM song s LEFT JOIN album a ON a.id = s.album_id
JOIN (VALUES
  ('composer',  'Bach'),
  ('composer',  'Beethoven'),
  ('composer',  'Mahler'),
  ('composer',  'Schubert'),
  ('composer',  'Schumann'),
  ('composer',  'Wagner'),
  ('composer',  'Messiaen'),
  ('composer',  'Liszt, Schubert and Wagner transcriptions'),
  ('jazz',      'Jazz, all'),
  ('opera',     'Strauss, Ariadne auf Naxos'),
  ('opera',     'Strauss, Salome x2'),
  ('classical', 'Verklärte Nacht x3'),
  ('classical', 'Elgar 3 sketches'),
  ('classical', 'Janáček, Pohádka'),
  ('pop',       'Beatles, 1962-1966'),
  ('pop',       'Beatles, Revolver'),
  ('pop',       'Sam Cooke'),
  ('pop',       'The Firm'),
  ('songs',     'Summertime'),
  ('songs',     'Silent Night'),
  ('songs',     'Body and Soul')
) p(area, pick) ON CASE p.pick
  -- With arrangers and joint composers: "Bach arr. Ferruccio Busoni", "Schumann, Shostakovich". But not C.P.E. Bach, Offenbach or Josef Wagner
  WHEN 'Bach'                            THEN regexp_matches(s.composer, '\bBach\b') AND s.composer NOT LIKE '%CPE%'
  WHEN 'Beethoven'                       THEN regexp_matches(s.composer, '\bBeethoven\b')
  WHEN 'Mahler'                          THEN regexp_matches(s.composer, '\bMahler\b')
  WHEN 'Schubert'                        THEN regexp_matches(s.composer, '\bSchubert\b')
  WHEN 'Schumann'                        THEN regexp_matches(s.composer, '\bSchumann\b')
  WHEN 'Wagner'                          THEN s.composer = 'Wagner'
  WHEN 'Messiaen'                        THEN s.composer = 'Messiaen'
  WHEN 'Liszt, Schubert and Wagner transcriptions' THEN s.composer = 'Liszt' AND (s.name LIKE 'Liszt/Wagner%' OR s.name LIKE 'Liszt/Schubert%' OR s.name LIKE '%Tristan & Isolde%' OR s.name LIKE '%from Parsifal%')
  WHEN 'Jazz, all'                       THEN s.genre ILIKE '%jazz%' OR a.name LIKE 'The Paris Concert%'  -- Oscar Peterson, without a genre
  WHEN 'Strauss, Ariadne auf Naxos'      THEN a.name = 'Strauss: Ariadne auf Naxos, Op.60'
  WHEN 'Strauss, Salome x2'              THEN a.name IN ('Strauss: Salome (Karajan)', 'Strauss, Salome (von Dohnányi)')
  WHEN 'Verklärte Nacht x3'              THEN s.name LIKE 'Verklarte Nacht%'
  WHEN 'Elgar 3 sketches'                THEN a.name = 'Elgar: The sketches for Symphony No. 3'  -- the other copy is "Elgar, Sketches"
  WHEN 'Janáček, Pohádka'                THEN s.name LIKE 'Pohadka%'
  WHEN 'Beatles, 1962-1966'              THEN a.name = '1962-1966'
  WHEN 'Beatles, Revolver'               THEN a.name = 'Revolver'
  WHEN 'Sam Cooke'                       THEN a.name = 'The Best Of Sam Cooke'
  WHEN 'The Firm'                        THEN a.name = 'The Firm'
  WHEN 'Summertime'                      THEN s.name ILIKE 'Summertime%' AND s.name NOT ILIKE 'Summertime Blues%'
  WHEN 'Silent Night'                    THEN s.name ILIKE 'Silent Night%'
  WHEN 'Body and Soul'                   THEN s.name ILIKE 'Body and Soul%'
END
WHERE NOT (s.has_video OR s.movie OR s.tv_show OR s.music_video);
