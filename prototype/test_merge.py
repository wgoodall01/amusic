# /// script
# requires-python = ">=3.10"
# dependencies = ["blake3", "duckdb==1.5.2", "jsonschema", "pyyaml"]
# ///
"""Tests for merge_batches.py and import_media.py.

    uv run prototype/test_merge.py
"""
import contextlib, io, sqlite3, subprocess, tempfile, unicodedata, unittest
from pathlib import Path

import import_media
from merge_batches import merge, same_people

HERE = Path(__file__).parent


def batch(name, comps, plays, **more):
    """One recording of each composition. plays: {composition: [what each song plays]}"""
    songs, recs = [], {}
    for i, (of, parts) in enumerate(plays.items(), 1):
        recs[f"R{i}"] = {"name": f"{name} {i}", "of": of, "tracks": {}, **more.get("rec", {})}
        for p in parts:
            songs.append({"song": f"{name}-{len(songs) + 1}"})
            recs[f"R{i}"]["tracks"][f"S{len(songs)}"] = p
    comps = {k: {"parts": {}, **v} for k, v in comps.items()}
    return name, songs, {"about": name, "compositions": comps, "recordings": recs, "albums": more.get("albums", {}), "skipped": {}}


class Merge(unittest.TestCase):
    def merge(self, *batches, **settled):
        said = []
        doc, songs, renamed = merge(list(batches), settled, {}, said.append)
        self.assertEqual(len(songs), len({s["song"] for s in songs}))
        played = [s for r in doc["recordings"].values() for s in r["tracks"]]
        self.assertEqual(sorted(played), sorted(f"S{i + 1}" for i in range(len(songs))))
        for r in doc["recordings"].values():
            comp = doc["compositions"][r["of"].split(".")[0]]
            for p in (p for ps in r["tracks"].values() for p in ps):
                self.assertTrue(p in doc["compositions"] or p in comp.get("parts", {}), p)
        return doc, songs, said

    def test_same_name_and_composer(self):
        doc, _, said = self.merge(
            batch("01", {"C1": {"name": "Tosca", "composer": "Puccini", "composed": "unknown"}}, {"C1": ["C1"]}),
            batch("02", {"C1": {"name": "Other", "composer": "Puccini"}, "C2": {"name": "tosca", "composer": "Puccini", "composed": 1900}}, {"C1": ["C1"], "C2": ["C2"]}))
        self.assertEqual(len(doc["compositions"]), 2)
        self.assertEqual({c.get("composed") for c in doc["compositions"].values()}, {1900, None})
        self.assertEqual(said, [])

    def test_arrangements_stay_apart(self):
        doc, *_ = self.merge(batch("01", {"C1": {"name": "Chaconne", "composer": "Bach"}}, {"C1": ["C1"]}),
                             batch("02", {"C1": {"name": "Chaconne", "composer": "Bach", "arranger": "Busoni"}}, {"C1": ["C1"]}))
        self.assertEqual(len(doc["compositions"]), 2)

    def test_musicbrainz_decides(self):
        one, two = {"name": "Prelude", "composer": "Bach", "mb": 1}, {"name": "Prelude", "composer": "Bach", "mb": 2}
        doc, *_ = self.merge(batch("01", {"C1": one}, {"C1": ["C1"]}), batch("02", {"C1": two}, {"C1": ["C1"]}))
        self.assertEqual(len(doc["compositions"]), 2)
        doc, *_ = self.merge(batch("01", {"C1": one}, {"C1": ["C1"]}), batch("02", {"C1": one | {"name": "Praeludium"}}, {"C1": ["C1"]}))
        self.assertEqual(len(doc["compositions"]), 1)

    def test_parts(self):
        whole = {"name": "Ring", "composer": "Wagner", "parts": {"C1.1": {"name": "Act I"}, "C1.2": {"name": "Act II"}, "C1.2.1": {"name": "Scene 1"}}}
        bit = {"name": "Ring", "composer": "Wagner", "parts": {"C1.1": {"name": "Aufzug 1"}, "C1.2": {"name": "Act II"}}}
        doc, _, said = self.merge(batch("01", {"C1": bit}, {"C1": ["C1.1", "C1.2"]}), batch("02", {"C1": whole}, {"C1": ["C1.1", "C1.2.1"]}))
        self.assertEqual(doc["recordings"]["R1"]["tracks"], {"S1": ["C1.1"], "S2": ["C1.2"]})
        self.assertIn("took Aufzug 1 for Act I", said[0])
        self.assertEqual({p: v["name"] for p, v in doc["compositions"]["C1"]["parts"].items()}, {"C1.1": "Act I", "C1.2": "Act II", "C1.2.1": "Scene 1"})

    def test_a_part_that_only_one_has(self):
        whole = {"name": "Suite", "composer": "X", "parts": {f"C1.{i}": {"name": n} for i, n in enumerate("abc", 1)}}
        bit = {"name": "Suite", "composer": "X", "parts": {"C1.1": {"name": "b"}, "C1.2": {"name": "z"}}}
        doc, _, said = self.merge(batch("01", {"C1": bit}, {"C1": ["C1.1", "C1.2"]}), batch("02", {"C1": whole}, {"C1": ["C1.1"]}))
        self.assertEqual([v["name"] for v in doc["compositions"]["C1"]["parts"].values()], ["a", "b", "c", "z"])
        self.assertEqual(doc["recordings"]["R1"]["tracks"], {"S1": ["C1.2"], "S2": ["C1.4"]})
        self.assertIn("no part like z", said[0])

    def test_disagreement_is_said(self):
        *_, said = self.merge(batch("01", {"C1": {"name": "A", "composer": "X", "composed": 1900}}, {"C1": ["C1"]}),
                              batch("02", {"C1": {"name": "A", "composer": "X", "composed": 1901}}, {"C1": ["C1"]}))
        self.assertEqual(said, ["C1 A: composed is 1900, and elsewhere 1901"])

    def test_settled(self):
        doc, *_ = self.merge(batch("01", {"C1": {"name": "A", "composer": "J. Bach"}}, {"C1": ["C1"]}),
                             batch("02", {"C1": {"name": "The A", "composer": "Johann Bach"}}, {"C1": ["C1"]}),
                             people={"Johann Bach": ["J. Bach"]}, compositions={"02/C1": ["01/C1"]})
        self.assertEqual([(c["name"], c["composer"]) for c in doc["compositions"].values()], [("The A", ["Johann Bach"])])

    def test_people(self):
        self.assertEqual(same_people({"Dvorak": 1, "Dvořák": 3, "Solti": 1, "Sir Solti": 2}, {"solti": {"x"}, "sir solti": {"x"}}, None),
                         {"Dvorak": "Dvořák", "Dvořák": "Dvořák", "Solti": "Sir Solti", "Sir Solti": "Sir Solti"})
        self.assertEqual(same_people({"A": 1, "B": 1, "b": 2, "C": 1}, {}, {"A": ["B"]}), {"A": "A", "B": "A", "b": "A", "C": "C"})

    def test_albums(self):
        album = lambda: {"A1": {"name": "Hits", "mb": 5, "recordings": ["R1"]}}
        doc, *_ = self.merge(batch("01", {"C1": {"name": "A"}}, {"C1": ["C1"]}, albums=album()), batch("02", {"C1": {"name": "B"}}, {"C1": ["C1"]}, albums=album()))
        self.assertEqual([a["recordings"] for a in doc["albums"].values()], [["R1", "R2"]])


    def test_a_split_recording(self):
        comp = {"C1": {"name": "Suite", "composer": "X", "parts": {"C1.1": {"name": "a"}, "C1.2": {"name": "b"}}}}
        def both(second, **other):
            one, two = batch("01", comp, {"C1": ["C1.2"]}, rec={"tags": "excerpt"}), batch("02", comp, {"C1": [second]}, rec={"tags": "excerpt", **other})
            for _, songs, doc in (one, two):
                doc["recordings"]["R1"].pop("name")
                songs[0]["album"] = "The Suite"
            return self.merge(one, two)[0]["recordings"]
        self.assertEqual(both("C1.1"), {"R1": {"of": "C1", "tags": [], "tracks": {"S2": ["C1.1"], "S1": ["C1.2"]}}})
        self.assertEqual(len(both("C1.2")), 2)    # another take
        self.assertEqual(len(both("C1.1", recorded=1990)), 2)


class Media(unittest.TestCase):
    def test_fills_in_and_notices_changes(self):
        with tempfile.TemporaryDirectory() as folder:
            root, library = Path(folder), Path(folder) / "library.db"
            name = "Dvořák/é.m4a"
            file = root / unicodedata.normalize("NFD", name)
            file.parent.mkdir()
            tone = lambda hz: subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", f"sine={hz}:d=5", str(file)], check=True)
            tone(440)
            db = sqlite3.connect(library)
            self.addCleanup(db.close)
            db.executescript((HERE / "schema.sql").read_text())
            db.execute("INSERT INTO rec(id, name) VALUES ('rec_1', 'r')")
            for i, path in enumerate((unicodedata.normalize("NFC", name), "gone.m4a"), 1):
                db.execute("INSERT INTO track(id, rec_id, position, path, mtime, title) VALUES (?, 'rec_1', ?, ?, 0, 't')", (f"trk_{i}", i, path))
            db.commit()
            run = lambda **k: self.quiet(library, root, **k)
            row = lambda: db.execute("SELECT length(blake3), length(audio_blake3), chromaprint IS NOT NULL, duration_ms, mtime, json_extract(probe, '$.format.format_name') FROM track JOIN track_probe ON track_id = track.id").fetchall()
            self.assertIn("not found: gone.m4a", run())
            (a, b, print_, ms, mtime, kind), = row()
            self.assertEqual((a, b, print_, mtime), (32, 32, 1, file.stat().st_mtime_ns))
            self.assertAlmostEqual(ms, 5000, delta=100)
            self.assertIn("m4a", kind)
            self.assertIn("0 files read", run())
            before = db.execute("SELECT blake3 FROM track WHERE blake3 IS NOT NULL").fetchall()
            tone(880)
            self.assertIn("1 files read", run())
            self.assertNotEqual(before, db.execute("SELECT blake3 FROM track WHERE blake3 IS NOT NULL").fetchall())

    def quiet(self, *a, **k):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            import_media.main(*a, **k)
        return out.getvalue()


if __name__ == "__main__":
    unittest.main()
