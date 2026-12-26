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
from batch_yaml import many, nodes
from merge_batches import merge, same_people, tidy

HERE = Path(__file__).parent


def batch(name, works, plays, **more):
    """One recording of each work. plays: {work: [what each song plays]}"""
    songs, recs = [], {}
    for i, parts in enumerate(plays.values(), 1):
        recs[f"R{i}"] = {"tracks": {}, **more.get("rec", {})}
        for p in parts:
            songs.append({"song": f"{name}-{len(songs) + 1}"})
            recs[f"R{i}"]["tracks"][f"S{len(songs)}"] = p
    works = {k: {"parts": {}, **v} for k, v in works.items()}
    return name, songs, {"about": name, "works": works, "recordings": {k: tidy(r) for k, r in recs.items()}, "skipped": {}}


class Merge(unittest.TestCase):
    def merge(self, *batches, **settled):
        said = []
        doc, songs, renamed = merge(list(batches), settled, {}, said.append)
        self.assertEqual(len(songs), len({s["song"] for s in songs}))
        played = {}
        for id, r in nodes({"all": {"tracks": doc["recordings"]}}):
            played |= {s: many(t["plays"] if isinstance(t, dict) else t) for s, t in r.get("tracks", {}).items() if s.startswith("S")}
        self.assertEqual(sorted(played), sorted(f"S{i + 1}" for i in range(len(songs))))
        for p in (p for ps in played.values() for p in ps):
            parts = doc["works"][p.split(".")[0]].get("parts", {})
            self.assertTrue(p in doc["works"] or p in parts, p)
            self.assertFalse([x for x in parts if x.startswith(p + ".")], p)
        return doc, songs, said

    def test_same_name_and_composer(self):
        doc, _, said = self.merge(
            batch("01", {"W1": {"name": "Tosca", "composer": "Puccini", "composed": "unknown"}}, {"W1": ["W1"]}),
            batch("02", {"W1": {"name": "Other", "composer": "Puccini"}, "W2": {"name": "tosca", "composer": "Puccini", "composed": 1900}}, {"W1": ["W1"], "W2": ["W2"]}))
        self.assertEqual(len(doc["works"]), 2)
        self.assertEqual({c.get("composed") for c in doc["works"].values()}, {1900, None})
        self.assertEqual(said, [])

    def test_arrangements_stay_apart(self):
        doc, *_ = self.merge(batch("01", {"W1": {"name": "Chaconne", "composer": "Bach"}}, {"W1": ["W1"]}),
                             batch("02", {"W1": {"name": "Chaconne", "composer": "Bach", "arranger": "Busoni"}}, {"W1": ["W1"]}))
        self.assertEqual(len(doc["works"]), 2)

    def test_musicbrainz_decides(self):
        one, two = {"name": "Prelude", "composer": "Bach", "mb": 1}, {"name": "Prelude", "composer": "Bach", "mb": 2}
        doc, *_ = self.merge(batch("01", {"W1": one}, {"W1": ["W1"]}), batch("02", {"W1": two}, {"W1": ["W1"]}))
        self.assertEqual(len(doc["works"]), 2)
        doc, *_ = self.merge(batch("01", {"W1": one}, {"W1": ["W1"]}), batch("02", {"W1": one | {"name": "Praeludium"}}, {"W1": ["W1"]}))
        self.assertEqual(len(doc["works"]), 1)

    def test_parts(self):
        whole = {"name": "Ring", "composer": "Wagner", "parts": {"W1.1": {"name": "Act I"}, "W1.2": {"name": "Act II"}, "W1.2.1": {"name": "Scene 1"}}}
        bit = {"name": "Ring", "composer": "Wagner", "parts": {"W1.1": {"name": "Aufzug 1"}, "W1.2": {"name": "Act II"}}}
        doc, _, said = self.merge(batch("01", {"W1": bit}, {"W1": ["W1.1", "W1.2"]}), batch("02", {"W1": whole}, {"W1": ["W1.1", "W1.2.1"]}))
        self.assertEqual(doc["recordings"]["R1"]["tracks"], {"S1": ["W1.1"], "S2": ["W1.2.1"]})
        self.assertIn("took Aufzug 1 for Act I", said[0])
        self.assertEqual({p: v["name"] for p, v in doc["works"]["W1"]["parts"].items()}, {"W1.1": "Act I", "W1.2": "Act II", "W1.2.1": "Scene 1"})

    def test_a_part_that_only_one_has(self):
        whole = {"name": "Suite", "composer": "X", "parts": {f"W1.{i}": {"name": n} for i, n in enumerate("abc", 1)}}
        bit = {"name": "Suite", "composer": "X", "parts": {"W1.1": {"name": "b"}, "W1.2": {"name": "z"}}}
        doc, _, said = self.merge(batch("01", {"W1": bit}, {"W1": ["W1.1", "W1.2"]}), batch("02", {"W1": whole}, {"W1": ["W1.1"]}))
        self.assertEqual([v["name"] for v in doc["works"]["W1"]["parts"].values()], ["a", "b", "c", "z"])
        self.assertEqual(doc["recordings"]["R1"]["tracks"], {"S1": ["W1.2"], "S2": ["W1.4"]})
        self.assertIn("no part like z", said[0])

    def test_disagreement_is_said(self):
        *_, said = self.merge(batch("01", {"W1": {"name": "A", "composer": "X", "composed": 1900}}, {"W1": ["W1"]}),
                              batch("02", {"W1": {"name": "A", "composer": "X", "composed": 1901}}, {"W1": ["W1"]}))
        self.assertEqual(said, ["W1 A: composed is 1900, and elsewhere 1901"])

    def test_settled(self):
        doc, *_ = self.merge(batch("01", {"W1": {"name": "A", "composer": "J. Bach"}}, {"W1": ["W1"]}),
                             batch("02", {"W1": {"name": "The A", "composer": "Johann Bach"}}, {"W1": ["W1"]}),
                             people={"Johann Bach": ["J. Bach"]}, works={"02/W1": ["01/W1"]})
        self.assertEqual([(c["name"], c["composer"]) for c in doc["works"].values()], [("The A", ["Johann Bach"])])

    def test_people(self):
        self.assertEqual(same_people({"Dvorak": 1, "Dvořák": 3, "Solti": 1, "Sir Solti": 2}, {"solti": {"x"}, "sir solti": {"x"}}, None),
                         {"Dvorak": "Dvořák", "Dvořák": "Dvořák", "Solti": "Sir Solti", "Sir Solti": "Sir Solti"})
        self.assertEqual(same_people({"A": 1, "B": 1, "b": 2, "C": 1}, {}, {"A": ["B"]}), {"A": "A", "B": "A", "b": "A", "C": "C"})

    def test_a_part_that_is_divided_elsewhere(self):
        one = {"name": "Ring", "composer": "Wagner", "parts": {"W1.1": {"name": "Act I"}, "W1.2": {"name": "Act II"}}}
        two = {"name": "Ring", "composer": "Wagner", "parts": {**one["parts"], "W1.2.1": {"name": "Scene 1"}, "W1.2.2": {"name": "Scene 2"}}}
        doc, _, said = self.merge(batch("01", {"W1": one}, {"W1": ["W1.1", "W1.2"]}), batch("02", {"W1": two}, {"W1": ["W1.2.1"]}))
        self.assertEqual(doc["recordings"]["R1"]["tracks"], {"S1": ["W1.1"], "S2": ["W1.2.1", "W1.2.2"]})
        self.assertIn("now plays W1.2.1, W1.2.2", said[0])

    def test_one_album_in_two_batches(self):
        def both(**other):
            hits = {"name": "Hits", "mb": 5, "groups": "Us", "recorded": 1990}
            return self.merge(batch("01", {"W1": {"name": "A"}}, {"W1": ["W1"]}, rec=dict(hits)),
                              batch("02", {"W1": {"name": "B"}}, {"W1": ["W1"]}, rec={**hits, **other}))[0]["recordings"]
        self.assertEqual(both(), {"R1": {"tracks": {"S1": ["W1"], "S2": ["W2"]}, "name": "Hits", "mb": 5, "groups": ["Us"], "recorded": 1990}})
        self.assertEqual(both(recorded=1991), {"R1": {"name": "Hits", "mb": 5, "tracks": {
            "R1.1": {"recorded": 1990, "groups": ["Us"], "tracks": {"S1": ["W1"]}},
            "R1.2": {"recorded": 1991, "groups": ["Us"], "tracks": {"S2": ["W2"]}}}}})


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
            for i, path in enumerate((unicodedata.normalize("NFC", name), "gone.m4a"), 1):
                db.execute("INSERT INTO asset(id, path, mtime, title) VALUES (?, ?, 0, 't')", (f"ast_{i}", path))
            db.commit()
            run = lambda **k: self.quiet(library, root, **k)
            row = lambda: db.execute("SELECT length(blake3), length(audio_blake3), chromaprint IS NOT NULL, duration_ms, mtime, json_extract(probe, '$.format.format_name') FROM asset JOIN asset_probe ON asset_id = asset.id").fetchall()
            self.assertIn("not found: gone.m4a", run())
            (a, b, print_, ms, mtime, kind), = row()
            self.assertEqual((a, b, print_, mtime), (32, 32, 1, file.stat().st_mtime_ns))
            self.assertAlmostEqual(ms, 5000, delta=100)
            self.assertIn("m4a", kind)
            self.assertIn("0 files read", run())
            before = db.execute("SELECT blake3 FROM asset WHERE blake3 IS NOT NULL").fetchall()
            tone(880)
            self.assertIn("1 files read", run())
            self.assertNotEqual(before, db.execute("SELECT blake3 FROM asset WHERE blake3 IS NOT NULL").fetchall())

    def quiet(self, *a, **k):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            import_media.main(*a, **k)
        return out.getvalue()


if __name__ == "__main__":
    unittest.main()
