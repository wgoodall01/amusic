# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2", "pyyaml"]
# ///
"""Tests for musicbrainz.py, on a dump of a few rows.

    uv run prototype/test_musicbrainz.py
"""
import io, tarfile, tempfile, unittest
from unittest import mock
from pathlib import Path

import duckdb

import describe, musicbrainz
from lookup import Lookup
from mbids import MusicBrainz, match
from musicbrainz import TABLES

ROWS = {  # only the columns that matter; the rest are \N
    "artist": [dict(id=1, gid="mbid-a1", name="Giuseppe Verdi", sort_name="Verdi, Giuseppe", type=1), dict(id=2, name="Arrigo Boito"), dict(id=4, name="Пётр", sort_name="Pyotr"),
               dict(id=3, name='Back\\\\slash "Quote"\\tTab')],
    "artist_credit": [dict(id=9, name="Verdi; Toscanini")],
    "artist_type": [dict(id=1, name="Person")],
    "link_type": [dict(id=1, name="composer"), dict(id=2, gid="3e48faba-ec01-47fd-8e89-30e81161661c", name="words"), dict(id=3, name="parts"), dict(id=4, name="performance"), dict(id=5, name="vocal"), dict(id=6, name="arrangement"), dict(id=7, name="arranger"), dict(id=8, name="producer")],
    "link": [dict(id=1, link_type=1, begin_year=1893, end_year=1893), dict(id=2, link_type=2), dict(id=3, link_type=3), dict(id=4, link_type=4), dict(id=5, link_type=5, begin_year=1949, end_year=1950), dict(id=6, link_type=6), dict(id=7, link_type=7, begin_year=1900), dict(id=8, link_type=8, begin_year=1999)],
    "link_attribute": [dict(link=5, attribute_type=7)], "link_attribute_type": [dict(id=7, name="baritone vocals")],
    "l_artist_work": [dict(id=1, link=1, entity0=1, entity1=1), dict(id=2, link=2, entity0=2, entity1=1), dict(id=3, link=7, entity0=4, entity1=3)],
    "l_work_work": [dict(id=1, link=3, entity0=1, entity1=2, link_order=1), dict(id=2, link=6, entity0=2, entity1=3)],
    "l_recording_work": [dict(id=1, link=4, entity0=5, entity1=2)],
    "l_artist_recording": [dict(id=1, link=5, entity0=3, entity1=5), dict(id=2, link=8, entity0=2, entity1=5)],
    "work": [dict(id=1, gid="mbid-w1", name="Falstaff", type=2), dict(id=2, name="Falstaff: Atto I"), dict(id=3, name="Воспоминание", comment="for piano")], "work_type": [dict(id=2, name="Opera")],
    "work_alias": [dict(id=1, work=3, name="Souvenir de Fálstaff")],
    "work_attribute": [dict(id=1, work=2, work_attribute_type=1, work_attribute_type_allowed_value=3)],
    "work_attribute_type": [dict(id=1, name="Key")], "work_attribute_type_allowed_value": [dict(id=3, value="C major")],
    "recording": [dict(id=5, gid="mbid-r5", name="Falstáff: Act I", artist_credit=9, length=1000)],
    "release": [dict(id=6, gid="mbid-l6", name="Falstaff", artist_credit=9)], "release_country": [dict(release=6, country=1, year=1950)],
    "isrc": [dict(id=1, recording=5, isrc="USRC17607839")], "cdtoc": [dict(id=1, track_offset="{150,9000}", leadout_offset=20000)], "medium_cdtoc": [dict(id=1, medium=7, cdtoc=1)],
    "medium": [dict(id=7, release=6, position=1)], "track": [dict(id=8, recording=5, medium=7, position=1, name="Act I", length=1000)],
}


class Load(unittest.TestCase):
    def test_load(self):
        with tempfile.TemporaryDirectory() as folder:
            dump, out = Path(folder) / "mbdump.tar.bz2", Path(folder) / "mb.duckdb"
            with tarfile.open(dump, "w:bz2") as tar:
                for table, columns in {"other": "x", **TABLES}.items():
                    text = "".join("\t".join(str(row.get(c, "\\N")) for c in columns.split()) + "\n" for row in ROWS.get(table, [])).encode()
                    info = tarfile.TarInfo(f"mbdump/{table}")
                    info.size = len(text)
                    tar.addfile(info, io.BytesIO(text))
            musicbrainz.main(dump, out)
            self.assertEqual(sorted(p.name for p in Path(folder).iterdir()), ["mb.duckdb", "mbdump.tar.bz2"])
            db = duckdb.connect(str(out), read_only=True)
            rows = lambda sql: db.execute(sql).fetchall()
            self.assertEqual(rows("SELECT role, artist, end_year FROM work_credit ORDER BY 1"), [("arranger", "Пётр", None), ("composer", "Giuseppe Verdi", 1893), ("librettist", "Arrigo Boito", None)])
            self.assertEqual(rows("SELECT relation, other_id, position FROM work_link ORDER BY other_id"), [("parts", 2, 1), ("arrangement", 3, None)])
            self.assertEqual(rows("SELECT name, kind, key FROM work ORDER BY id"), [("Falstaff", "Opera", None), ("Falstaff: Atto I", None, "C major"), ("Воспоминание", None, None)])
            self.assertEqual(rows("SELECT name, artist, first_released, plain FROM recording"), [("Falstáff: Act I", "Verdi; Toscanini", 1950, "falstaff act i")])
            self.assertEqual(rows("SELECT role, detail, artist FROM recording_credit ORDER BY 1 DESC"), [("vocal", "baritone vocals", 'Back\\slash "Quote" Tab'), ("producer", None, "Arrigo Boito")])
            self.assertEqual(rows("SELECT id FROM work WHERE plain = amusic.plain('FALSTAFF')"), [(1,)])
            self.assertEqual(rows("SELECT * FROM isrc"), [("USRC17607839", 5)])
            self.assertEqual(rows("SELECT * FROM disc"), [("{150,9000}", 20000, 6, 1)])
            singer = 'Back\\slash "Quote" Tab [baritone vocals]'
            self.assertEqual(rows("SELECT mb, composers, composed, librettists, part_of, recordings FROM amusic.works_v WHERE title LIKE 'Fal%' ORDER BY mb"),
                             [(1, "Giuseppe Verdi", "1893", "Arrigo Boito", None, 0), (2, None, None, None, "Falstaff (mb 1)", 1)])
            self.assertEqual(rows("SELECT mb, others, find FROM amusic.works_v WHERE find LIKE '%souvenir de falstaff%' AND find_people LIKE '%pyotr%'"),
                             [(3, "arranger: Пётр [Pyotr] (1900)", "воспоминание | souvenir de falstaff")])
            self.assertEqual(rows("SELECT whole_mb, place, mb, key FROM amusic.work_parts_v"), [(1, [1], 2, "C major")])
            self.assertEqual(rows("SELECT title, comment, relation, original, original_composers FROM amusic.work_links_v WHERE find_original LIKE '%atto i%'"),
                             [("Воспоминание", "for piano", "is an arrangement of", "Falstaff: Atto I", "Giuseppe Verdi")])
            self.assertEqual(rows("SELECT recorded, performers, works, first_release FROM amusic.recordings_v WHERE find LIKE 'falstaff%'"), [("1949-1950", singer, "Falstaff: Atto I (mb 2)", 1950)])
            self.assertEqual(rows("SELECT mb, tracks, recorded, performers FROM amusic.releases_v"), [(6, 1, "1949-1950", singer)])
            self.assertEqual(rows("SELECT disc, position, title, performers FROM amusic.release_tracks_v WHERE release_mb = 6"), [(1, 1, "Act I", singer)])
            db.close()
            musicbrainz.views(out)      # again
            look = Lookup(out)
            self.assertEqual([w[:2] for w in look.works("falstaff", "Verdi")], [(1, "Falstaff")])
            self.assertEqual(look.credits("work_credit", "work_id", 1), ["composer: Giuseppe Verdi (1893)", "librettist: Arrigo Boito"])
            self.assertEqual(look.works("Falstaff", "Elgar"), [])
            self.assertEqual(look.originals(3), ["arrangement of: Falstaff: Atto I, by Giuseppe Verdi"])
            self.assertEqual(look.release("Falstaff", "Verdi"), ["Falstaff - Verdi; Toscanini  mb 6, released 1950, 1 tracks", 'vocal: Back\\slash "Quote" Tab [baritone vocals] (1949-1950)'])
            look.db.close()
            song = lambda i, name, composer, album: dict(song=f"s{i}", name=name, composer=composer, album=album, path=f"{album}/{i}.m4a")
            songs = [song(0, "Falstaff - Act I", "Verdi, Giuseppe", "Verdi [Disc 1]"), song(1, "Verdi/Liszt - Rigoletto", "Liszt", "Mixed"), *(song(i, f"Song {i}", None, "Songs") for i in range(2, 5)), song(5, "Otello", "Verdi", "More Verdi"), song(6, "Falstaff - Act II", "Giuseppe Verdi", "Verdi [Disc 1]")]
            with mock.patch.object(describe, "MOST", 2):
                self.assertEqual([(who, [s["song"] for s in rows], hard) for who, rows, hard in describe.plan(songs, out)], [("verdi", ["s0", "s6", "s5"], 0), (None, ["s1"], 1), (None, ["s2", "s3", "s4"], 0)])
            mb = MusicBrainz(out)
            self.assertEqual(mb.called("Falstaff (abridged)", ["Giuseppe Verdi"]), [(1, "Falstaff", None)])
            self.assertEqual(mb.called("Falstaff", ["Edward Elgar"]), [])
            self.assertEqual(mb.entry("work", 1), ("mbid-w1", ["Falstaff"], {"giuseppe verdi", "arrigo boito"}))
            self.assertEqual(mb.entry("work", 99), None)
            self.assertEqual(mb.people["giuseppe verdi"], {"mbid-a1"})
            self.assertEqual(match(mb, {"xid ": "Universal:isrc:USRC17607839"}), {"mb_recording": "mbid-r5"})
            self.assertEqual(match(mb, {"iTunes_CDDB_1": "8010010B+20000+2+150+9000", "iTunes_CDDB_TrackNumber": "1/2"}), {"mb_recording": "mbid-r5", "mb_release": "mbid-l6"})
            self.assertEqual(match(mb, {"iTunes_CDDB_1": "8010010B+20001+2+150+9000", "iTunes_CDDB_TrackNumber": "1"}), {})
            mb.db.close()


if __name__ == "__main__":
    unittest.main()
