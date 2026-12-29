# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Tests for match.py, on a few small CDs.

    uv run prototype/test_match.py
"""
import tempfile, unittest
from pathlib import Path

import duckdb

import match

SECOND = 44100
# Releases, and the seconds each track lasts. Release 1 also has a table of contents
RELEASES = {1: ("Exact", [100, 200, 300, 150, 250]), 2: ("Near", [111, 222, 333, 144, 255]), 3: ("Box", [500, 410, 320, 230, 140, 450, 460]), 4: ("Twins", [90, 80, 70]), 5: ("Later twins", [95, 85, 75]), 6: ("Single", [400]), 7: ("Close", [171, 282, 393, 204, 315])}


def library(at, albums):
    """Write what match.py reads. Each album is its name, its CD's id, its files' (track, seconds, and place in the
    table of contents), and that table."""
    with duckdb.connect(str(at / "mb.duckdb")) as db:
        db.execute("CREATE TABLE release(id BIGINT, gid VARCHAR, name VARCHAR, artist VARCHAR, year BIGINT); CREATE TABLE track(release_id BIGINT, disc BIGINT, position BIGINT, name VARCHAR, ms BIGINT)")
        for id, (name, lengths) in RELEASES.items():
            db.execute("INSERT INTO release VALUES (?, ?, ?, 'Somebody', 2000)", [id, f"gid{id}", name])
            db.executemany("INSERT INTO track VALUES (?, 1, ?, ?, ?)", [(id, i, f"{name} {i}", s * 1000) for i, s in enumerate(lengths, 1)])
        db.execute("CREATE TABLE disc AS SELECT '{150,7650,22650,45150,56400}' AS offsets, 75150 AS leadout, 1::BIGINT AS release_id, 1::BIGINT AS disc")
    files, songs, order = [], [], 0
    for album, cd, tracks, *toc in albums:
        for track, seconds, *place in tracks:
            order += 1
            path = f"{order}.m4a"
            files.append((path, round(seconds * SECOND), True, cd, len(tracks) if cd or toc else None, track, toc[0] if toc else None, place[0] if place else None))
            songs.append((str(order), f"file:///AJGiTunes/{path}", f"{album} {track}", album, max(t[0] for t in tracks), order))
    with duckdb.connect() as db:
        db.execute("CREATE TABLE f(path VARCHAR, samples BIGINT, exact BOOLEAN, cd VARCHAR, cd_tracks BIGINT, track BIGINT, toc BIGINT[], toc_track BIGINT)")
        db.executemany("INSERT INTO f VALUES (?, ?, ?, ?, ?, ?, ?, ?)", files)
        db.execute(f"COPY (SELECT *, cd AS cddb, 1::BIGINT AS disc FROM f) TO '{at / 'files.parquet'}'")
    with duckdb.connect(str(at / "it.duckdb")) as db:
        db.execute("CREATE TABLE song(id VARCHAR, location VARCHAR, name VARCHAR, album VARCHAR, track_count BIGINT, added BIGINT, artist VARCHAR, album_artist VARCHAR, composer VARCHAR, genre VARCHAR, year BIGINT)")
        db.executemany("INSERT INTO song(id, location, name, album, track_count, added) VALUES (?, ?, ?, ?, ?, ?)", songs)
        db.execute("ALTER TABLE song ADD COLUMN date_added TIMESTAMP; UPDATE song SET date_added = TIMESTAMP '2020-01-01' + to_minutes(added)")


class Match(unittest.TestCase):
    def found(self, *albums):
        with tempfile.TemporaryDirectory() as folder:
            at = Path(folder)
            library(at, albums)
            with match.match(at / "out.duckdb", at / "files.parquet", at / "mb.duckdb", at / "it.duckdb", say=lambda _: None) as db:
                return db.execute("""SELECT f.album, m.confidence::VARCHAR, m.release_id, count(*), any_value(u.lane) FROM file_match m JOIN file f ON f.id = m.file_id JOIN unit u USING (unit)
                    GROUP BY 1, 2, 3 ORDER BY 1, 3""").fetchall()

    def test_confidence(self):
        cd = lambda *seconds: list(enumerate(seconds, 1))
        self.assertEqual(self.found(
            ("A", "a", cd(100, 200, 300, 150, 250)),
            ("B", "b", cd(171.5, 282.5, 393.5, 204.5, 315.5)),
            ("C", "c", cd(113, 224, 335, 146, 257)),
            ("D", "d", cd(117, 228, 339, 150, 261)),
            ("E", "e", cd(900, 800, 700, 600, 501)),
        ), [("A", "exact", 1, 5, "accept"), ("B", "high", 7, 5, "accept"), ("C", "medium", 2, 5, "cheap agent"), ("D", "low", 2, 5, "cheap agent"), ("E", "ai", None, 5, "expensive agent")])

    def test_a_doubtful_cd_makes_its_release_doubtful(self):
        cd = lambda *seconds: list(enumerate(seconds, 1))
        self.assertEqual(self.found(("Sure", "a", cd(111, 222, 333, 144, 255)), ("Unsure", "b", cd(113, 224, 335, 146, 257))),
                         [("Sure", "exact", 2, 5, "cheap agent"), ("Unsure", "medium", 2, 5, "cheap agent")])

    def test_part_of_a_longer_cd(self):
        self.assertEqual(self.found(("Box part", "x", list(enumerate([410, 320, 230, 140, 450], 1)))), [("Box part", "medium", 3, 5, "cheap agent")])

    def test_cds_in_one_album_are_split_by_when_they_were_added(self):
        self.assertEqual(self.found(("Twins", None, [(1, 90), (2, 80), (3, 70), (1, 95), (2, 85), (3, 75)])), [("Twins", "exact", 4, 3, "accept"), ("Twins", "exact", 5, 3, "accept")])

    def test_tracks_renumbered_for_each_work(self):
        toc = [150, 7650, 22650, 45150, 56400, 75150]
        self.assertEqual(self.found(("Two works", None, [(1, 100, 1), (2, 200, 2), (1, 300, 3), (2, 150, 4), (3, 250, 5)], toc)), [("Two works", "exact", 1, 5, "accept")])

    def test_a_single_needs_a_name(self):
        self.assertEqual(self.found(("Single", "s", [(1, 400)]), ("Different", "t", [(1, 400)])), [("Different", "ai", None, 1, "expensive agent"), ("Single", "low", 6, 1, "cheap agent")])


if __name__ == "__main__":
    unittest.main()
