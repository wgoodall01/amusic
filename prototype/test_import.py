# /// script
# requires-python = ">=3.10"
# dependencies = ["jsonschema", "pyyaml", "duckdb==1.5.2"]
# ///
"""Tests for import_batch.py.

    uv run prototype/test_import.py
"""
import copy, json, re, sqlite3, subprocess, sys, tempfile, unittest
from pathlib import Path

import batch_yaml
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


class Yaml(Import):
    """The same, written as an agent writes it."""
    TEXT = """
about: A test.
compositions:
  C1:
    name: Symphony No. 5
    composer: Gustav Mahler
    librettist: none
    composed: 1902
    type: symphony
    period: late romantic
    notes: {composed: Revised until 1911}
    parts:
      C1.1: Part One
      C1.1.1: Trauermarsch
      C1.1.2: {name: Sturm, key: A minor}
recordings:
  R1:
    of: C1
    recorded: 1973-02
    conductor: Herbert von Karajan
    groups: Berlin Philharmonic
    tracks: {S1: C1.1.1, S2: [C1.1.1, C1.1.2], S3: C1.1.2}
skipped: {S4: Silence.}
"""

    def convert(self, *swaps):
        text = self.TEXT
        for a, b in swaps:
            self.assertIn(a, text)
            text = text.replace(a, b)
        library = {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")}
        return batch_yaml.to_spec(text, SONGS, library)

    def test_good(self):
        spec, problems, _ = self.convert()
        self.assertEqual(problems, [])
        self.assertEqual(self.check(spec).found, [])
        self.assertEqual(self.db.execute("SELECT name FROM rec").fetchall(), [("Herbert von Karajan, 1973-02",)])
        self.assertEqual(self.db.execute("SELECT c.name FROM track_comp JOIN comp c ON c.id = comp_id JOIN track t ON t.id = track_id ORDER BY t.position, c.position").fetchall(),
                         [("Trauermarsch",), ("Trauermarsch",), ("Sturm",), ("Sturm",)])
        self.assertEqual(self.db.execute("SELECT value, note FROM tagging WHERE note IS NOT NULL").fetchall(), [("1902", "Revised until 1911")])

    def test_errors(self):
        for message, *swap in (
            ("doesn't say who wrote the words", "    librettist: none\n", ""),
            ("doesn't say when it was recorded", "    recorded: 1973-02\n", ""),
            ("is there twice", "    composed: 1902\n", "    composed: 1902\n    composed: 1903\n"),
            ("is not a part of anything", "C1.1.2: {", "C1.2.2: {"),
            ("should be C1.1.2", "C1.1.2: {", "C1.1.3: {"),
            ("isn't in compositions", "S1: C1.1.1", "S1: C1.4"),
            ("1 songs are in no recording", "skipped: {S4: Silence.}", ""),
            ("is used 2 times", "S4: Silence.", "S3: Silence."),
            ("has no field artist", "    of: C1", "    of: C1\n    artist: x"),
            ("Quote a note", "{composed: Revised until 1911}", "{composed: Revised, until 1911}"),
            ("not YAML", "about: A test.", "about: [A test."),
        ):
            with self.subTest(message):
                self.assertTrue(any(s == "error" and re.search(message, m) for s, _, m in self.convert(swap)[1]), self.convert(swap)[1])

    def test_a_cast_needs_no_roles(self):
        spec, problems, _ = self.convert(("type: symphony", "type: opera"), ("    groups: Berlin", "    soloists: [Maria Callas, Tito Gobbi]\n    groups: Berlin"))
        self.assertEqual(problems, [])
        self.assertEqual(spec["recs"][0]["attrs"]["soloist"], ["person:Maria Callas", "person:Tito Gobbi"])

    def test_traditional(self):
        spec, problems, _ = self.convert(("composer: Gustav Mahler", "composer: traditional"), ("librettist: none", "librettist: traditional"))
        self.assertEqual(problems, [])
        self.assertIn("traditional", spec["comps"][0]["tags"])
        self.assertNotIn("composer", spec["comps"][0]["attrs"])
        self.assertNotIn("librettist", spec["comps"][0]["attrs"])

    def test_partial(self):
        text = self.TEXT.replace("skipped: {S4: Silence.}", "")
        spec, problems, _ = batch_yaml.to_spec(text, SONGS, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")}, partial=True)
        self.assertEqual(problems, [])
        batch = Batch(self.db, {s["song"]: dict(s) for s in SONGS}, self.dir, partial=True)
        batch.run(spec)
        self.assertEqual(batch.found, [])

    def test_guide(self):
        """The example in importing.md is right."""
        pages = {f"{i}.yaml": part.split("```")[0] for i, part in enumerate((HERE / "importing.md").read_text().split("```yaml\n")[1:])}
        self.assertEqual(len(pages), 3)
        songs = [{**SONGS[0], "song": f"{n:016X}"} for n in range(1, 13)]
        spec, problems, _ = batch_yaml.to_spec(pages, songs, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")})
        self.assertEqual([m[:28] for _, _, m in problems], ["has an mb, but there is no M"] * 3 + ["5 songs are in no recording:"])
        self.assertEqual([r["name"] for r in spec["recs"][-2:]], ["Ella Fitzgerald, 1956"] * 2)

    def test_musicbrainz(self):
        """mb becomes an MBID, on the work and on whoever is credited there under the same name."""
        class Fake:
            people = {"gustav mahler": {"gid-mahler"}, "herbert von karajan": {"gid-1", "gid-2"}}
            def entry(self, kind, id):
                return {7: ("gid-5", ["Symphonie Nr. 5", "Symphony no. 5 in C-sharp minor"], {"gustav mahler"}),
                        8: ("gid-x", ["Rusalka"], {"antonin dvorak"}), 9: ("gid-y", ["Symphony No. 5"], {"jean sibelius"})}.get(id)
        def convert(mb):
            text = self.TEXT.replace("    composed: 1902\n", f"    composed: 1902\n    mb: {mb}\n" if mb else "    composed: 1902\n")
            songs = [{**SONGS[0], "mb_recording": "gid-r"}, *SONGS[1:]]
            return batch_yaml.to_spec(text, songs, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")}, Fake())
        for mb, severity, message in ((None, "error", "doesn't say which MusicBrainz entry"), (3, "error", "no work 3"), ("Mahler", "error", "is the number"), (8, "warning", "but mb 8 is Rusalka"), (9, "warning", "by someone else")):
            with self.subTest(message):
                self.assertTrue(any(s == severity and message in m for s, _, m in convert(mb)[1]), convert(mb)[1])
        spec, problems, _ = convert(7)
        self.assertEqual(problems, [])
        self.assertEqual([p[:2] for p in convert("unknown")[1]], [("open", "mb")])
        batch = self.check(spec)
        batch.name_people(Fake.people)
        self.assertEqual([m for _, _, m in batch.found], ["MusicBrainz has 2 people of this name on these works, so neither id is stored"])
        self.assertEqual(self.db.execute("""SELECT substr(node_id, 1, 3), value FROM tagging JOIN attr a ON a.id = attr_id WHERE a.name = 'mbid' ORDER BY 1""").fetchall(),
                         [("cmp", "gid-5"), ("tag", "gid-mahler"), ("trk", "gid-r")])

    def test_anchors(self):
        spec, problems, _ = self.convert(("compositions:", "shared:\n  p: &p {period: modern, type: symphony}\ncompositions:"),
                                         ("    type: symphony\n    period: late romantic", "    <<: *p\n    period: romantic"))
        self.assertEqual(problems, [])
        self.assertEqual(spec["comps"][0]["tags"], ["type:symphony", "period:romantic"])


if __name__ == "__main__":
    unittest.main()
