# /// script
# requires-python = ">=3.10"
# dependencies = ["jsonschema"]
# ///
"""Tests for import_batch.py.

    uv run test_import.py
"""
import copy, json, re, sqlite3, subprocess, sys, tempfile, unittest
from pathlib import Path

from import_batch import HERE, Batch, alike
from vocabulary import load

SONGS = [{"song": f"{n:016X}", "album": "A", "track": n, "name": f"Song {n}", "path": f"{n}.m4a", "ms": 1000} for n in range(1, 5)]
TRACK = lambda n, *plays: {"song": f"{n:016X}", "plays": list(plays)}
GOOD = {
    "v": 1, "about": "A test.",
    "tags": [{"kind": "person", "name": "Gustav Mahler", "sort_name": "Mahler, Gustav"}, {"kind": "group", "name": "Berlin Philharmonic"}],
    "comps": [{"ref": "m5", "name": "Symphony No. 5", "tags": ["type:symphony", "period:late romantic"],
               "attrs": {"composer": "person:Gustav Mahler", "composed": "1902"}, "parts": [{"name": "Trauermarsch"}, {"name": "Sturm"}]}],
    "recs": [{"ref": "r", "name": "Berlin, 1973", "tags": [{"tag": "group:Berlin Philharmonic", "note": "a note"}], "attrs": {"recorded": "1973"},
              "tracks": [TRACK(1, "m5/1"), TRACK(2, "m5/2"), TRACK(3)]}],
    "releases": [{"name": "Mahler 5", "recs": ["r"]}],
    "skip": [{"song": f"{4:016X}", "why": "Silence."}],
}


class Import(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        for song in SONGS:
            (self.dir / song["path"]).touch()
        self.db = sqlite3.connect(self.dir / "library.db")
        self.addCleanup(self.db.close)
        self.db.execute("PRAGMA foreign_keys = ON")
        self.db.executescript((HERE / "schema.sql").read_text())
        load(self.db)
        self.db.commit()

    def check(self, spec):
        batch = Batch(self.db, {s["song"]: dict(s) for s in SONGS}, self.dir)
        batch.run(spec)
        return batch

    def finds(self, severity, message, change):
        """Changing the good batch like this gives such a diagnostic."""
        spec = copy.deepcopy(GOOD)
        change(spec)
        found = self.check(spec).found
        self.db.rollback()
        self.assertTrue(any(s == severity and re.search(message, m) for s, _, m in found), (message, found))

    def test_good(self):
        batch = self.check(GOOD)
        self.assertEqual([m for _, _, m in batch.found], ['"Song 3" plays nothing. That is right for applause or talk, and nothing else'])
        self.assertEqual(self.db.execute("SELECT path, c.name FROM track t LEFT JOIN track_comp ON track_id = t.id LEFT JOIN comp c ON c.id = comp_id ORDER BY t.position").fetchall(),
                         [("1.m4a", "Trauermarsch"), ("2.m4a", "Sturm"), ("3.m4a", None)])
        self.assertEqual(self.db.execute("SELECT note FROM tagging WHERE note IS NOT NULL").fetchall(), [("a note",)])
        self.assertIn("    note: group:Berlin Philharmonic: a note", batch.lines)
        self.assertEqual(self.db.execute("SELECT count(*) FROM release_rec").fetchone(), (1,))

    def test_errors(self):
        comp, rec = lambda s: s["comps"][0], lambda s: s["recs"][0]
        for message, change in (
            ("is not one of", lambda s: s["tags"][0].update(kind="form")),
            ("Additional properties", lambda s: rec(s).update(artist="x")),
            ("required property", lambda s: rec(s).pop("tracks")),
            ("is missing", lambda s: s.pop("skip")),
            ("used twice", lambda s: rec(s)["tracks"].append(TRACK(1, "m5/1"))),
            ("also used", lambda s: s["skip"].append({"song": f"{1:016X}", "why": "x"})),
            ("no song", lambda s: rec(s)["tracks"].append(TRACK(9))),
            ("no work", lambda s: rec(s)["tracks"][0].update(plays=["m6"])),
            ("has 2 parts", lambda s: rec(s)["tracks"][0].update(plays=["m5/3"])),
            ("no comp", lambda s: rec(s)["tracks"][0].update(plays=["cmp_0000000000000000"])),
            ("no rec", lambda s: s["releases"][0].update(recs=["x"])),
            ("ref m5 is used twice", lambda s: s["comps"].append(comp(s))),
            ("in this file twice", lambda s: s["tags"].append(s["tags"][0])),
            ("Did you mean person:Gustav Mahler", lambda s: comp(s)["attrs"].update(composer="person:Mahler")),
            ("no attribute", lambda s: comp(s)["attrs"].update(movement=1)),
            ("does not apply", lambda s: comp(s)["attrs"].update(recorded="1973")),
            ("does not accept", lambda s: comp(s)["attrs"].update(composer="live")),
            ("wrong kind", lambda s: comp(s)["attrs"].update(composed="1902-13")),
            ("single value", lambda s: comp(s)["attrs"].update(composed=["1902", "1903"])),
            ("imply itself", lambda s: s["tags"].append({"name": "x", "implies": ["x"]})),
        ):
            with self.subTest(message):
                self.finds("error", message, change)
        (self.dir / "1.m4a").unlink()
        self.finds("error", "no file", lambda s: None)

    def test_warnings(self):
        comp, rec = lambda s: s["comps"][0], lambda s: s["recs"][0]
        for message, change in (
            ("a lot like type:symphony, in the library", lambda s: s["tags"].append({"kind": "type", "name": "Symphonie"})),
            ("a lot like person:Gustav Mahler, also new", lambda s: s["tags"].append({"kind": "person", "name": "Mahler"})),
            ("nothing uses", lambda s: s["tags"].append({"name": "x"})),
            ("already in the library", lambda s: s["tags"].append({"kind": "genre", "name": "jazz"})),
            ("no sort_name", lambda s: s["tags"][0].pop("sort_name")),
            ("implied by type:symphony", lambda s: comp(s)["tags"].append("genre:classical")),
            ("has no composer", lambda s: comp(s)["attrs"].pop("composer")),
            ("no composed date", lambda s: comp(s)["attrs"].pop("composed")),
            ("no period", lambda s: comp(s)["tags"].pop()),
            ("no type", lambda s: comp(s)["tags"].pop(0)),
            ("more than one key", lambda s: comp(s)["tags"].extend(["key:C major", "key:D major"])),
            ("already has a work called", lambda s: s["comps"].append(comp(s) | {"ref": "again"})),
            ("no performers", lambda s: rec(s).pop("tags")),
            ("no recorded date", lambda s: rec(s).pop("attrs")),
            ("before Symphony No. 5 was composed", lambda s: rec(s)["attrs"].update(recorded="1899")),
            ("Doesn't it belong on the comp", lambda s: rec(s)["tags"].append("key:C major")),
            ("no note to say why", lambda s: rec(s)["tags"].append("needs review")),
            ("which has parts", lambda s: rec(s)["tracks"][0].update(plays=["m5"])),
            ("comes before it in", lambda s: (rec(s)["tracks"][0].update(plays=["m5/2"]), rec(s)["tracks"][1].update(plays=["m5/1"]))),
            ("comes before the previous track", lambda s: rec(s)["tracks"].reverse()),
            ("no track plays 1 part", lambda s: rec(s)["tracks"][1].update(plays=[])),
        ):
            with self.subTest(message):
                self.finds("warning", message, change)

    def test_a_second_batch(self):
        self.check(GOOD)
        batch = self.check(GOOD)
        messages = "\n".join(m for _, _, m in batch.found)
        for message in ("person:Gustav Mahler is already in the library", "already has a work called Symphony No. 5", '"Song 1" is already in the library'):
            self.assertIn(message, messages)

    def test_alike(self):
        for a, b, words, same in (("Dvořák", "dvorak", 0, 1), ("Solti", "Georg Solti", 1, 1), ("Solti", "Georg Solti", 0, 0), ("Knappertbusch", "Knappertsbusch", 0, 1),
                                  ("Symphony No. 5", "Symphony No. 6", 0, 0), ("horn", "harp", 0, 0), ("cantata", "toccata", 0, 0)):
            self.assertEqual(alike(a, b, words=bool(words)), bool(same), (a, b))

    def test_the_library_changes_only_with_yes_and_no_errors(self):
        file = self.dir / "b.json"
        file.with_suffix(".songs.jsonl").write_text("\n".join(map(json.dumps, SONGS)))

        def run(spec, *args):
            file.write_text(json.dumps(spec))
            done = subprocess.run([sys.executable, HERE / "import_batch.py", file, "--library", self.dir / "library.db", "--media", self.dir, *args],
                                  capture_output=True, text=True)
            return done.returncode, self.db.execute("SELECT count(*) FROM comp").fetchone()[0]
        self.assertEqual(run(GOOD), (0, 0))
        self.assertEqual(run(GOOD | {"skip": []}, "--yes"), (1, 0))
        self.assertEqual(run(GOOD, "--yes"), (0, 3))


if __name__ == "__main__":
    unittest.main()
