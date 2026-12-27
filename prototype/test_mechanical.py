# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Tests for mechanical.py, on one CD and a few loose files.

    uv run prototype/test_mechanical.py
"""
import tempfile, unittest
from pathlib import Path

import duckdb

import mechanical

MUSICBRAINZ = """
CREATE SCHEMA amusic;
CREATE TABLE artist AS SELECT * FROM (VALUES (1, 'a1', 'Gustav Mahler', 'Mahler, Gustav', 'Person', 1860, 1911, '', 'gustav mahler'), (2, 'a2', 'Rafael Kubelík', 'Kubelík, Rafael', 'Person', 1914, 1996, '', 'rafael kubelik'),
    (3, 'a3', 'Bavarian RSO', 'Bavarian RSO', 'Orchestra', NULL, NULL, '', 'bavarian rso'), (4, 'a4', 'Edward Elgar', 'Elgar, Edward', 'Person', 1857, 1934, '', 'edward elgar')) t(id, gid, name, sort_name, kind, begin_year, end_year, comment, plain);
CREATE TABLE artist_alias AS SELECT 3 AS artist_id, 'BRSO' AS name, 'brso' AS plain;
CREATE TABLE work AS SELECT * FROM (VALUES (1, 'w1', 'Symphony no. 1 in D major “Titan”', 'Symphony', '', NULL, ''), (2, 'w2', 'Symphony no. 1 in D major “Titan”: I. Langsam', NULL, '', NULL, ''), (3, 'w3', 'Symphony no. 1 in D major “Titan”: II. Kräftig bewegt', NULL, '', NULL, ''),
    (4, 'w4', 'Symphony no. 1 in D major “Titan”: III. Feierlich', NULL, '', NULL, ''), (5, 'w5', 'Symphony no. 1 in A-flat major, op. 55', 'Symphony', '', 'A-flat major', ''), (6, 'w6', 'Symphony no. 1 in A-flat major, op. 55: III. Adagio', NULL, '', NULL, '')) t(id, gid, name, kind, comment, key, plain);
CREATE TABLE work_alias(work_id BIGINT, name VARCHAR, plain VARCHAR);
CREATE TABLE work_credit AS SELECT * FROM (VALUES (1, 'composer', 1, 'Gustav Mahler', 1887, 1888), (5, 'composer', 4, 'Edward Elgar', 1907, 1908)) t(work_id, role, artist_id, artist, begin_year, end_year);
CREATE TABLE work_link(work_id BIGINT, relation VARCHAR, other_id BIGINT, position BIGINT, words VARCHAR);
CREATE TABLE amusic.work_part AS SELECT * FROM (VALUES (1, 2, [1]), (1, 3, [2]), (1, 4, [3]), (5, 6, [3])) t(whole, part, place);
CREATE TABLE recording AS SELECT 10 + i AS id, 'r' || i AS gid, 'Movement ' || i AS name, 'Mahler; Kubelík' AS artist, i * 100000 AS ms, '' AS comment, 1968 AS first_released, 'movement ' || i AS plain FROM range(1, 4) t(i);
CREATE TABLE recording_work AS SELECT 10 + i AS recording_id, 1 + i AS work_id, 'live' AS detail, NULL::BIGINT AS begin_year, NULL::BIGINT AS end_year FROM range(1, 4) t(i);
CREATE TABLE recording_credit AS SELECT 10 + i AS recording_id, * FROM range(1, 4) t(i), (VALUES ('conductor', NULL::VARCHAR, 2, 'Rafael Kubelík', 1967, 1967), ('performing orchestra', NULL, 3, 'Bavarian RSO', NULL, NULL)) c(role, detail, artist_id, artist, begin_year, end_year);
CREATE TABLE release AS SELECT 20 AS id, 'l1' AS gid, 'Symphonie Nr. 1' AS name, 'Mahler; BRSO, Rafael Kubelík' AS artist, 1968 AS year, '' AS comment, '' AS plain;
CREATE TABLE track AS SELECT 20 AS release_id, 1 AS disc, i AS position, 'Movement ' || i AS name, 10 + i AS recording_id, i * 100000 AS ms FROM range(1, 4) t(i);
CREATE TABLE disc AS SELECT '{150,7650,22650}' AS offsets, 45150 AS leadout, 20 AS release_id, 1 AS disc;
CREATE TABLE isrc(isrc VARCHAR, recording_id BIGINT);
"""
SONGS = """CREATE TABLE song AS SELECT i AS id, 'file:///AJGiTunes/' || CASE WHEN i < 4 THEN 'cd/' || i ELSE 'x/' || i END || '.m4a' AS location, CASE i WHEN 4 THEN 'Symphony No.1 in A flat major, Op.55 (Menuhin) - III. Adagio' WHEN 5 THEN 'Doodle' ELSE 'Track ' || i END AS name,
    CASE i WHEN 5 THEN 'The Nobodies' END AS artist, NULL::VARCHAR AS album_artist, CASE i WHEN 4 THEN 'Elgar' WHEN 5 THEN 'Ann Onym' END AS composer, CASE WHEN i < 4 THEN 'Mahler 1' ELSE 'Loose' END AS album,
    CASE i WHEN 5 THEN 'Rock' ELSE 'Classical' END AS genre, 1990 AS year, NULL::VARCHAR AS grouping, NULL::VARCHAR AS comments FROM range(1, 6) t(i)"""
# The CD's tracks last 100, 200 and 300 s. The second file is a sector longer, as one is without its exact length
FILES = """COPY (SELECT CASE WHEN i < 4 THEN 'cd/' || i ELSE 'x/' || i END || '.m4a' AS path, CASE WHEN i < 4 THEN i * 7500 + (i = 2)::INT ELSE 40000 + i END::BIGINT AS sectors, i <> 2 AS exact, i * 100000 AS ms, NULL::BIGINT[] AS toc, NULL::BIGINT AS toc_track,
    CASE WHEN i < 4 THEN '3+ABC' END AS cddb, CASE WHEN i < 4 THEN '3+ABC' END AS cd, CASE WHEN i < 4 THEN 3 END::BIGINT AS cd_tracks, NULL::VARCHAR AS isrc, NULL::BIGINT AS store_id, NULL::BIGINT AS store_album, 1::BIGINT AS disc, i AS track, NULL::VARCHAR AS error
    FROM range(1, 6) t(i)) TO '{}'"""


class Mechanical(unittest.TestCase):
    def test_library(self):
        with tempfile.TemporaryDirectory() as folder:
            at = Path(folder)
            for name, sql in (("mb", MUSICBRAINZ), ("it", SONGS), ("scan", FILES.format(at / "files.parquet"))):
                with duckdb.connect(str(at / name)) as db:
                    db.execute(sql)
            found = mechanical.work_out(at / "files.parquet", at / "mb", at / "it", at / "work")
            self.assertEqual(found.execute("SELECT how, count(*) FROM found GROUP BY 1 ORDER BY 1").fetchall(), [("nothing", 2), ("whole CD", 3)])
            db, refused = mechanical.write(found, at / "library.db")
            self.assertEqual(refused, {})
            rows = lambda sql, *args: db.execute(sql, args).fetchall()
            says = lambda name: {(a or "", v) for a, v in rows("""SELECT a.name, coalesce(t.name, g.value) FROM tagging g LEFT JOIN attr a ON a.id = g.attr_id LEFT JOIN tag t ON t.id = g.tag_id
                JOIN (SELECT id, name FROM work WHERE parent_id IS NULL UNION ALL SELECT id, name FROM rec) n ON n.id = g.node_id WHERE n.name = ?""", name)}
            # What the CD says of every track is said of the album
            self.assertEqual(says("Symphonie Nr. 1"), {("", "album"), ("", "live"), ("mbid", "l1"), ("released", "1968"), ("recorded", "1967"), ("conductor", "Rafael Kubelík"), ("performer", "Bavarian RSO"),
                                                       ("album_artist", "Rafael Kubelík"), ("album_artist", "Bavarian RSO")})
            self.assertEqual(rows("SELECT a.path, w.name, p.name FROM asset a JOIN rec r ON r.asset_id = a.id JOIN rec_work x ON x.rec_id = r.id JOIN work w ON w.id = x.work_id LEFT JOIN work p ON p.id = w.parent_id ORDER BY 1"),
                             [("cd/1.m4a", "Langsam", "Symphony No. 1"), ("cd/2.m4a", "Kräftig bewegt", "Symphony No. 1"), ("cd/3.m4a", "Feierlich", "Symphony No. 1"),
                              ("x/4.m4a", "Adagio", "Symphony No. 1"),      # by its title alone: Elgar's, not Mahler's
                              ("x/5.m4a", "Doodle", None)])
            self.assertEqual(says("Symphony No. 1"), {("", v) for v in ("symphony", "late romantic", "D major", "A-flat major")} | {      # which imply classical, romantic and major
                ("composer", "Gustav Mahler"), ("composer", "Edward Elgar"), ("composed", "1888"), ("composed", "1908"), ("nickname", "Titan"), ("opus_no", "55"), ("mbid", "w1"), ("mbid", "w5")})
            self.assertEqual(says("Doodle"), {("composer", "Ann Onym"), ("", "rock")})
            self.assertEqual(rows("SELECT count(*) FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE t.name = 'needs review'"), [(1,)])     # of the album they are both on
            found.close()
            db.close()


if __name__ == "__main__":
    unittest.main()
