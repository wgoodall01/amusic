# /// script
# requires-python = ">=3.10"
# dependencies = ["jsonschema", "pyyaml", "duckdb==1.5.2"]
# ///
"""Tests for import_batch.py.

    uv run prototype/test_import.py
"""
import copy, json, re, sqlite3, subprocess, sys, tempfile, unittest
from pathlib import Path

import batch_yaml, describe
from import_batch import HERE, Batch, alike
from vocabulary import load

SONGS = [{"song": f"{n:016X}", "album": "A", "track": n, "name": f"Song {n}", "path": f"{n}.m4a", "ms": 1000} for n in range(1, 5)]
TRACK = lambda n, *plays: {"song": f"{n:016X}", "plays": list(plays)}
GOOD = {
    "v": 1, "about": "A test.",
    "tags": [{"kind": "person", "name": "Gustav Mahler", "sort_name": "Mahler, Gustav"}, {"kind": "group", "name": "Berlin Philharmonic"}],
    "works": [{"ref": "m5", "name": "Symphony No. 5", "tags": ["type:Symphony", "period:Late Romantic"],
               "attrs": {"composer": "person:Gustav Mahler", "composed": "1902"}, "parts": [{"name": "Trauermarsch"}, {"name": "Sturm"}]}],
    "recs": [{"name": "Mahler 5", "attrs": {"recorded": "1973", "performer": {"value": "group:Berlin Philharmonic", "note": "a note"}},
              "parts": [TRACK(1, "m5/1"), TRACK(2, "m5/2"), TRACK(3)]}],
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
        self.assertEqual([m for _, _, m in batch.found], ['"Song 3" plays nothing. That is right for applause, talk and commentary, and nothing else'])
        self.assertEqual(self.db.execute("SELECT path, c.name FROM rec t JOIN asset a ON a.id = asset_id LEFT JOIN rec_work ON rec_id = t.id LEFT JOIN work c ON c.id = work_id ORDER BY t.position").fetchall(),
                         [("1.m4a", "Trauermarsch"), ("2.m4a", "Sturm"), ("3.m4a", None)])
        self.assertEqual(self.db.execute("SELECT note FROM tagging WHERE note IS NOT NULL").fetchall(), [("a note",)])
        self.assertIn("    note: performer=group:Berlin Philharmonic: a note", batch.lines)
        self.assertEqual(self.db.execute("SELECT name FROM rec WHERE parent_id IS NULL").fetchall(), [("Mahler 5",)])

    def test_errors(self):
        work, rec = lambda s: s["works"][0], lambda s: s["recs"][0]
        for message, change in (
            ("is not one of", lambda s: s["tags"][0].update(kind="form")),
            ("Additional properties", lambda s: rec(s).update(artist="x")),
            ("required property", lambda s: rec(s).pop("parts")),
            ("should not be valid", lambda s: rec(s)["parts"][0].update(parts=[TRACK(4)])),
            ("is missing", lambda s: s.pop("skip")),
            ("used twice", lambda s: rec(s)["parts"].append(TRACK(1, "m5/1"))),
            ("also used", lambda s: s["skip"].append({"song": f"{1:016X}", "why": "x"})),
            ("no song", lambda s: rec(s)["parts"].append(TRACK(9))),
            ("no work", lambda s: rec(s)["parts"][0].update(plays=["m6"])),
            ("has 2 parts", lambda s: rec(s)["parts"][0].update(plays=["m5/3"])),
            ("no work", lambda s: rec(s)["parts"][0].update(plays=["wrk_0000000000000000"])),
            ("which has parts", lambda s: rec(s)["parts"][0].update(plays=["m5"])),
            ("ref m5 is used twice", lambda s: s["works"].append(work(s))),
            ("in this file twice", lambda s: s["tags"].append(s["tags"][0])),
            ("Did you mean person:Gustav Mahler", lambda s: work(s)["attrs"].update(composer="person:Mahler")),
            ("no attribute", lambda s: work(s)["attrs"].update(movement=1)),
            ("does not apply", lambda s: work(s)["attrs"].update(recorded="1973")),
            ("does not accept", lambda s: work(s)["attrs"].update(composer="Christmas")),
            ("wrong kind", lambda s: work(s)["attrs"].update(composed="1902-13")),
            ("single value", lambda s: work(s)["attrs"].update(composed=["1902", "1903"])),
            ("imply itself", lambda s: s["tags"].append({"name": "x", "implies": ["x"]})),
        ):
            with self.subTest(message):
                self.finds("error", message, change)
        (self.dir / "1.m4a").unlink()
        self.finds("error", "no file", lambda s: None)

    def test_warnings(self):
        work, rec = lambda s: s["works"][0], lambda s: s["recs"][0]
        for message, change in (
            ("a lot like type:Symphony, in the library", lambda s: s["tags"].append({"kind": "type", "name": "Symphonie"})),
            ("a lot like person:Gustav Mahler, also new", lambda s: s["tags"].append({"kind": "person", "name": "Mahler"})),
            ("nothing uses", lambda s: s["tags"].append({"name": "x"})),
            ("already in the library", lambda s: s["tags"].append({"kind": "genre", "name": "Jazz"})),
            ("no sort_name", lambda s: s["tags"][0].pop("sort_name")),
            ("implied by type:Symphony", lambda s: work(s)["tags"].append("genre:Classical")),
            ("has no composer", lambda s: work(s)["attrs"].pop("composer")),
            ("no composed date", lambda s: work(s)["attrs"].pop("composed")),
            ("no period", lambda s: work(s)["tags"].pop()),
            ("no type", lambda s: work(s)["tags"].pop(0)),
            ("more than one key", lambda s: work(s)["tags"].extend(["key:C Major", "key:D Major"])),
            ("already has a work called", lambda s: s["works"].append(work(s) | {"ref": "again"})),
            ("no performers", lambda s: rec(s)["attrs"].pop("performer")),
            ("Is it a performer", lambda s: rec(s).update(tags=["group:Berlin Philharmonic"])),
            ("no recorded date", lambda s: rec(s).pop("attrs")),
            ("before Symphony No. 5 was composed", lambda s: rec(s)["attrs"].update(recorded="1899")),
            ("Doesn't it belong on the work", lambda s: rec(s).update(tags=["key:C Major"])),
            ("no note to say why", lambda s: rec(s).update(tags=["Needs Review"])),
            ("comes before it in", lambda s: (rec(s)["parts"][0].update(plays=["m5/2"]), rec(s)["parts"][1].update(plays=["m5/1"]))),
            ("comes before the previous track", lambda s: rec(s)["parts"].reverse()),
            ("again, after other tracks", lambda s: rec(s)["parts"].append(TRACK(4, "m5/2")) or s.pop("skip")),
            ("another date or conductor", lambda s: rec(s)["parts"][0].update(attrs={"recorded": "1974"})),
            ("said there", lambda s: rec(s)["parts"][0].update(attrs={"recorded": "1973"})),
            ("Say it once", lambda s: [t.update(tags=["variant:Live"]) for t in rec(s)["parts"]]),
            ("no track plays 1 part", lambda s: rec(s)["parts"][1].update(plays=[])),
        ):
            with self.subTest(message):
                self.finds("warning", message, change)

    def test_a_tree(self):
        """What is said of the album holds for its parts, and the closest date counts."""
        spec = copy.deepcopy(GOOD)
        two, three = spec["recs"][0]["parts"][1:]
        spec["recs"][0]["parts"][1:] = [{"attrs": {"recorded": "1974"}, "parts": [two, three]}]
        messages = [m for _, _, m in self.check(spec).found]
        self.assertEqual(len(messages), 1, messages)
        self.assertEqual(self.db.execute("SELECT count(*) FROM rec p JOIN rec c ON c.parent_id = p.id WHERE p.parent_id IS NOT NULL").fetchone(), (2,))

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
            return done.returncode, self.db.execute("SELECT count(*) FROM work").fetchone()[0]
        self.assertEqual(run(GOOD), (0, 0))
        self.assertEqual(run(GOOD | {"skip": []}, "--yes"), (1, 0))
        self.assertEqual(run(GOOD, "--yes"), (0, 3))
        # The app's schema takes all of it, under its own names
        subprocess.run(["uv", "run", HERE / "to_library.py", self.dir / "library.db", self.dir / "app", "Mine"], check=True, capture_output=True)
        file, = (self.dir / "app").glob("lib_*.db")
        app = sqlite3.connect(file)
        self.addCleanup(app.close)
        self.assertEqual(app.execute("SELECT attr FROM tagging WHERE attr IS NOT NULL ORDER BY 1").fetchall(), [("_composed",), ("_performer",), ("_recorded",), ("composer",)])


class Yaml(Import):
    """The same, written as an agent writes it."""
    TEXT = """
about: A test.
groups: [Berlin Philharmonic]
works:
  W1:
    name: Symphony No. 5
    composer: Gustav Mahler
    librettist: none
    composed: 1902
    type: Symphony
    period: Late Romantic
    notes: {composed: Revised until 1911}
    parts:
      W1.1: Part One
      W1.1.1: Trauermarsch
      W1.1.2: {name: Sturm, key: A minor}
recordings:
  R1:
    recorded: 1973-02
    conductor: Herbert von Karajan
    performers: Berlin Philharmonic
    tracks: {S1: W1.1.1, S2: [W1.1.1, W1.1.2], S3: W1.1.2}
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
        self.assertEqual(self.db.execute("SELECT name FROM rec").fetchall(), [("Symphony No. 5: Part One",), (None,), (None,), (None,)])
        self.assertEqual(self.db.execute("SELECT c.name FROM rec_work p JOIN work c ON c.id = work_id JOIN rec t ON t.id = rec_id ORDER BY t.position, p.position").fetchall(),
                         [("Trauermarsch",), ("Trauermarsch",), ("Sturm",), ("Sturm",)])
        self.assertEqual(self.db.execute("SELECT value, note FROM tagging WHERE note IS NOT NULL").fetchall(), [("1902", "Revised until 1911")])

    def test_errors(self):
        for message, *swap in (
            ("doesn't say who wrote the words", "    librettist: none\n", ""),
            ("doesn't say when Symphony No. 5 was recorded", "    recorded: 1973-02\n", ""),
            ("is there twice", "    composed: 1902\n", "    composed: 1902\n    composed: 1903\n"),
            ("is not a part of anything", "W1.1.2: {", "W1.2.2: {"),
            ("should be W1.1.2", "W1.1.2: {", "W1.1.3: {"),
            ("isn't in works", "S1: W1.1.1", "S1: W1.4"),
            ("1 songs are in no recording", "skipped: {S4: Silence.}", ""),
            ("is used 2 times", "S4: Silence.", "S3: Silence."),
            ("has no field of", "  R1:", "  R1:\n    of: W1"),
            ("should be R1.1", "S3: W1.1.2", "R1.2: {tracks: {S3: W1.1.2}}"),
            ("neither|is a song|A song is S1", "S3: W1.1.2", "S3: W1.1.2, X: W1.1.2"),
            ("needs a name", "tracks: {S1: W1.1.1, S2: [W1.1.1, W1.1.2], S3: W1.1.2}", "tracks: {S1: none, S2: none, S3: none}"),
            ("Quote a note", "{composed: Revised until 1911}", "{composed: Revised, until 1911}"),
            ("not YAML", "about: A test.", "about: [A test."),
        ):
            with self.subTest(message):
                self.assertTrue(any(s == "error" and re.search(message, m) for s, _, m in self.convert(swap)[1]), self.convert(swap)[1])

    def test_a_cast_needs_no_roles(self):
        spec, problems, _ = self.convert(("type: Symphony", "type: Opera"), ("    performers: Berlin", "    vocalists: [Maria Callas, Tito Gobbi]\n    performers: Berlin"))
        self.assertEqual(problems, [])
        self.assertEqual(spec["recs"][0]["attrs"]["vocalist"], ["person:Maria Callas", "person:Tito Gobbi"])

    def test_tags_are_in_title_case(self):
        spec, *_ = self.convert(("type: Symphony", "type: symphony"), ("period: Late Romantic", "period: late romantic"))
        self.assertEqual(spec["works"][0]["tags"], ["type:Symphony", "period:Late Romantic"])

    def test_traditional(self):
        spec, problems, _ = self.convert(("composer: Gustav Mahler", "composer: traditional"), ("librettist: none", "librettist: traditional"))
        self.assertEqual(problems, [])
        self.assertIn("Traditional", spec["works"][0]["tags"])
        self.assertNotIn("composer", spec["works"][0]["attrs"])
        self.assertNotIn("librettist", spec["works"][0]["attrs"])

    def test_partial(self):
        text = self.TEXT.replace("skipped: {S4: Silence.}", "")
        spec, problems, _ = batch_yaml.to_spec(text, SONGS, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")}, partial=True)
        self.assertEqual(problems, [])
        batch = Batch(self.db, {s["song"]: dict(s) for s in SONGS}, self.dir, partial=True)
        batch.run(spec)
        self.assertEqual(batch.found, [])

    def test_guide(self):
        """The example in METADATA_GUIDE.md is right."""
        pages = {f"{i}.yaml": part.split("```")[0] for i, part in enumerate((HERE.parent / "METADATA_GUIDE.md").read_text().split("```yaml\n")[1:])}
        self.assertEqual(len(pages), 7)
        # They are parts of one batch, with some works left out
        pages["9.yaml"] = "works:\n" + "".join(f"  {w}: {{name: {w}, composer: x, librettist: none, composed: 1900{parts}}}\n" for w, parts in (
            ("W10", ", parts: {W10.1: a, W10.2: b}"), ("W11", ""), ("W12", ""), ("W13", ", parts: {W13.1: a, W13.2: b}"), ("W14", ", parts: {W14.1: a, W14.2: b}"), ("W15", ""), ("W16", ""), ("W17", ""), ("W18", "")))
        songs = [{**SONGS[0], "song": f"{n:016X}"} for n in range(1, 25)]
        spec, problems, _ = batch_yaml.to_spec(pages, songs, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")})
        self.assertEqual([m[:28] for _, _, m in problems], ["has an mb, but there is no M"] * 11 + ["5 songs are in no recording:"])
        self.assertEqual([r["name"] for r in spec["recs"]],
                         ["Tosca (Highlights)", "Cry Me a River", "Cry Me a River", "Mountain Greenery", "Ten Cents a Dance", "Local Hero",
                          "César Franck: Symphony in D minor / Pierre-Octave Ferroud: Symphony in A", "Soul Station", "Lines in Wax"])
        self.assertEqual([len(r.get("parts", ())) for r in spec["recs"]], [3, 0, 0, 0, 0, 4, 2, 3, 2])
        batch = Batch(self.db, {s["song"]: {**s, "path": SONGS[0]["path"].replace(".m4a", f" {i}.m4a")} for i, s in enumerate(songs)}, self.dir, partial=True)
        for song in batch.songs.values():
            (self.dir / song["path"]).touch()
        batch.run(spec)
        self.assertEqual([d for d in batch.found if d[0] == "error"], [])

    def test_over_two_pages(self):
        """A recording goes on in the next file with its tracks, and nothing else."""
        one = self.TEXT.replace(", S3: W1.1.2}", "}").replace("skipped: {S4: Silence.}", "")
        def problems(more):
            return batch_yaml.to_spec({"1": one, "2": more + "\nskipped: {S4: Silence.}"}, SONGS, {tuple(t) for t in self.db.execute("SELECT kind, name FROM tag")})[:2]
        spec, found = problems("recordings: {R1: {tracks: {S3: W1.1.2}}}")
        self.assertEqual((len(spec["recs"][0]["parts"]), found), (3, []))
        for more in ("{R1: {recorded: 1974, tracks: {S3: W1.1.2}}}", "{R1: {tracks: {S1: W1.1.2}}}"):
            self.assertIn("write only its `tracks`", problems("recordings: " + more)[1][0][2])

    def test_versions_need_parts(self):
        """Or the app takes a song and its remix for one performance."""
        text = self.TEXT.replace("skipped: {S4: Silence.}", "")
        def errors(tracks):
            doc = re.sub(r"    tracks: \{S1.*", "    tracks: " + tracks, text)
            spec, problems, _ = batch_yaml.to_spec(doc, SONGS, {tuple(t) for t in self.db.execute("SELECT kind, name FROM tag")}, partial=True)
            self.assertEqual([m for s, _, m in problems if s == "error"], [])
            batch = Batch(self.db, {s["song"]: dict(s) for s in SONGS}, self.dir, partial=True)
            batch.run(spec)
            return [m for s, _, m in batch.found if s == "error"]
        found = errors("{S1: W1.1.1, S2: {plays: W1.1.1, variant: Remix}}")
        self.assertEqual(len(found), 1, found)
        self.assertIn("are Remix, but the app takes them all for one performance", found[0])
        self.db.rollback()
        self.assertEqual(errors("{R1.1: {tracks: {S1: W1.1.1}}, R1.2: {variant: Remix, tracks: {S2: W1.1.1}}}"), [])

    def test_a_song_alone_is_a_track(self):
        spec, *_ = self.convert(("S1: W1.1.1, S2: [W1.1.1, W1.1.2], S3: W1.1.2", "S1: {plays: W1.1.1, variant: Live}"))
        rec, = spec["recs"]
        self.assertEqual((rec["name"], rec["song"], "variant:Live" in rec["tags"], rec["attrs"]["recorded"]), ("Symphony No. 5: Trauermarsch", SONGS[0]["song"], True, "1973-02"))

    def test_a_single_is_a_track(self):
        """With one song. It keeps what's said of a record. A record with one song that isn't a single has a track in it."""
        swap = lambda tags: ("    tracks: {S1: W1.1.1, S2: [W1.1.1, W1.1.2], S3: W1.1.2}", f"    name: Sturm!\n    album_artist: Berlin Philharmonic\n    released: 1974\n    tags: {tags}\n    tracks: {{S1: W1.1.1}}")
        rec, = self.convert(swap("single"))[0]["recs"]
        self.assertEqual((rec["name"], rec["song"], rec["tags"]), ("Sturm!", SONGS[0]["song"], ["Single"]))
        self.assertEqual((rec["attrs"]["album_artist"], rec["attrs"]["released"]), ("group:Berlin Philharmonic", "1974"))
        rec, = self.convert(swap("album"))[0]["recs"]
        self.assertEqual(len(rec["parts"]), 1)

    def test_missing_tracks(self):
        read = lambda text: batch_yaml.to_spec(text, SONGS, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")})[:2]
        text = '''
works:
  W1: {name: Symphony No. 5, composer: Gustav Mahler, librettist: none, composed: 1902, parts: {W1.1: Trauermarsch, W1.2: Sturm}}
recordings:
  R1:
    name: Mahler 5
    recorded: 1973
    conductor: Georg Solti
    tracks: {S1: W1.1, M1: W1.2, M2: unknown, S2: none, S3: none}
skipped: {S4: Silence.}
'''
        spec, problems = read(text)
        self.assertEqual([m for s, _, m in problems if s == "error"], [])
        batch = self.check(spec)
        self.assertEqual([m for s, _, m in batch.found if s == "error" or "part" in m], [])
        self.assertEqual(batch.count["missing tracks"], 2)
        self.assertEqual(self.db.execute("""SELECT r.position, r.asset_id IS NULL, w.name FROM rec r LEFT JOIN rec_work ON rec_id = r.id LEFT JOIN work w ON w.id = work_id
            WHERE r.parent_id IS NOT NULL ORDER BY 1""").fetchall(), [(0, 0, "Trauermarsch"), (1, 1, "Sturm"), (2, 1, None), (3, 0, None), (4, 0, None)])
        for message, a, b in (("no `mb` to know that from", "M2: unknown", "M2: {name: Scherzo}"), ("there 2 times", "S3: none}", "S3: none}\n  R2: {name: B, tracks: {M1: unknown, S4: none}}"),
                              ("none of our songs", "\nskipped", "\n  R2: {name: B, tracks: {M3: unknown}}\nskipped")):
            errors = [m for s, _, m in read(text.replace(a, b))[1] if s == "error"]
            self.assertTrue(any(message in m for m in errors), (message, errors))

    def test_gaps(self):
        song = lambda n, **more: {"album": "A", "disc": 1, "track": n, "name": f"Song {n}", "path": f"A/{n}.m4a", **more}
        gap = "(track {} of the album isn't in the library)".format
        page, = batch_yaml.pages([song(1), song(4), song(5)])
        self.assertIn(gap("2, 3") + "\n  S2 ", page)
        # What's in the library isn't missing, even if it's no part of the batch
        page, = batch_yaml.pages([song(n, rest=[(1, 2, "Else")]) for n in (1, 4, 5)])
        self.assertIn("these 1 songs of this album", page)
        self.assertIn(gap("3") + "\n  S2 ", page)
        # We have only a few of these, or no numbers
        self.assertNotIn("isn't in the library", "".join(batch_yaml.pages([song(2), song(12)]) + batch_yaml.pages([song(None), song(3)])))

    def test_groups(self):
        """A name is a person's, unless `groups` has it, wherever it is."""
        spec, *_ = self.convert(("    performers: Berlin Philharmonic", "    soloists: Emerson\n    performers: [Berlin Philharmonic, Flux Pavilion]"), ("groups: [", "groups: [Emerson, "))
        self.assertEqual({k: spec["recs"][0]["attrs"][k] for k in ("soloist", "performer")},
                         {"soloist": ["group:Emerson"], "performer": ["group:Berlin Philharmonic", "person:Flux Pavilion"]})
        _, problems, _ = self.convert(("groups: [Berlin Philharmonic]\n", ""))
        self.assertIn(("warning", "person Berlin Philharmonic", "sounds like a group. If it is one, add it to `groups`, at the top of the page"), problems)

    def test_musicbrainz(self):
        """mb becomes an MBID, on the work and on whoever is credited there under the same name."""
        class Fake:
            people = {"gustav mahler": {"gid-mahler"}, "herbert von karajan": {"gid-1", "gid-2"}}
            def entry(self, kind, id):
                return {7: ("gid-5", ["Symphonie Nr. 5", "Symphony no. 5 in C-sharp minor"], {"gustav mahler"}),
                        8: ("gid-x", ["Rusalka"], {"antonin dvorak"}), 9: ("gid-y", ["Symphony No. 5"], {"jean sibelius"})}.get(id)
            def years(self, work):
                return {1901, 1902}, 1950
            def called(self, name, people):
                return [(5, "Symphonie Nr. 5", "first version")] if name == "Symphony No. 5" else []
            of = []
            def originals(self, work):
                return self.of
        def convert(mb):
            text = self.TEXT.replace("    composed: 1902\n", f"    composed: 1902\n    mb: {mb}\n" if mb else "    composed: 1902\n")
            songs = [{**SONGS[0], "mb_recording": "gid-r"}, *SONGS[1:]]
            return batch_yaml.to_spec(text, songs, {(kind, name) for kind, name in self.db.execute("SELECT kind, name FROM tag")}, Fake())
        def dated(when, note=None, on_file=None):
            text = self.TEXT.replace("    composed: 1902\n", f"    composed: {when}\n    mb: 7\n").replace("    notes: {composed: Revised until 1911}\n", f'    notes: {{composed: "{note}"}}\n' if note else "")
            return [m for severity, _, m in batch_yaml.to_spec(text, [{**song, "year": on_file} for song in SONGS], set(), Fake())[1] if severity == "error"]
        self.assertIn("MusicBrainz has 1901, 1902, and no file says it", dated(1904)[0])
        self.assertIn("only has the year that a recording came out", dated(1950)[0])
        self.assertIn("MusicBrainz says it was written in 1901-1902", dated("unknown")[0])
        for fine in (dated("unknown", "The entry is of another piece"), dated(1901), dated(1904, batch_yaml.REMEMBERED), dated(1904, on_file=1904)):
            self.assertEqual(fine, [])
        for mb, severity, message in ((None, "error", "doesn't say which MusicBrainz entry"), (3, "error", "no work 3"), ("Mahler", "error", "is the number"), (8, "warning", "but mb 8 is Rusalka"), (9, "warning", "by someone else")):
            with self.subTest(message):
                self.assertTrue(any(s == severity and message in m for s, _, m in convert(mb)[1]), convert(mb)[1])
        spec, problems, _ = convert(7)
        self.assertEqual(problems, [])
        Fake.of = [("based on", "Rusalka: Act I", ["Antonín Dvořák"], {"antonin dvorak"})]
        self.assertIn("based on Rusalka: Act I, by Antonín Dvořák, who isn't its composer here", convert(7)[1][0][2])
        Fake.of = [("arrangement", "Symphony No. 5", ["Густав Малер"], {"gustav mahler"})]
        self.assertEqual(convert(7)[1], [])
        self.assertEqual([p[:2] for p in convert("unknown")[1]], [("warning", "W1"), ("open", "mb")])
        self.assertIn("but it has mb 5: Symphonie Nr. 5 [first version]", convert("none")[1][0][2])
        batch = self.check(spec)
        batch.name_people(Fake.people)
        self.assertEqual([m for _, _, m in batch.found], ["MusicBrainz has 2 people of this name on these works, so neither id is stored"])
        self.assertEqual(self.db.execute("""SELECT substr(node_id, 1, 3), value FROM tagging JOIN attr a ON a.id = attr_id WHERE a.name = 'mbid' ORDER BY 1""").fetchall(),
                         [("rec", "gid-r"), ("tag", "gid-mahler"), ("wrk", "gid-5")])

    def test_a_chain(self):
        """The next agent goes on in the same document, and isn't asked again about what was there."""
        one = "works:\n  W1: {name: A, composer: X, librettist: unknown, composed: 1900}\nrecordings:\n  R1:\n    name: Album\n    album_artist: Y\n    released: 1950\n    tracks: {S1: {plays: W1, recorded: 1950}}\n"
        two = "works:\n  W2: {name: B, composer: X, librettist: unknown, composed: 1901}\nrecordings:\n  R1:\n    tracks: {S2: {plays: W1, recorded: 1950}, S3: {plays: W2, recorded: 1950}}\n"
        pages = {"01.yaml": one, "02.yaml": two}
        asked = lambda since: next(m for s, at, m in batch_yaml.to_spec(pages, SONGS, set(), since=since)[1] if at == "librettist")
        self.assertIn("W1 A, W2 B", asked(None))
        self.assertIn("0 of 1 say who wrote the words. Still to find out: W2 B", asked("02.yaml"))
        old = batch_yaml.before(pages, "02.yaml")
        self.assertEqual(old[0], {"W1", "S1"})
        found = [("warning", "works[0]", "has no type"), ("error", "works[0]", "is broken"), ("warning", "works[1]", "has no type"),
                 ("warning", "tags[1]", "the new tag person:X is a lot like person:Y, also new. Are they the same?"), ("warning", "tags[2]", "the new tag person:Z is a lot like person:Y, also new. Are they the same?")]
        self.assertEqual([(at, m[:20]) for _, at, m in batch_yaml.group(found, {"works[0]": "W1", "works[1]": "W2"}, old)], [("W1", "is broken"), ("W2", "has no type"), ("tags[2]", "the new tag person:Z")])

    def test_stopped(self):
        """Codex refuses in several wordings, and a stopped link goes on with its last conversation."""
        for text in ("Your workspace is out of credits. Add credits to continue.", "You've hit your usage limit."):
            self.assertTrue(describe.used_up(text))
        self.assertFalse(describe.used_up("stream disconnected"))
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "log-01.jsonl"
            self.assertIsNone(describe.conversation(log))
            log.write_text('{"type":"thread.started","thread_id":"a"}\n{"type":"turn.started"}\n{"type":"thread.started","thread_id":"b"}\n')
            self.assertEqual(describe.conversation(log), "b")

    def test_links(self):
        """Up to 128 songs, to the end of an album if that isn't too few. The first of a chain is hard, and so is what has hard albums."""
        page = lambda n, on=False: "ALBUM X" + " (continued)" * on + "\n" + "".join(f"  S{i}  Song  (1:00)\n" for i in range(n))
        cut = lambda pages, hard, chain: [(*b["pages"], *b["songs"], b["hard"]) for b in describe.links(pages, hard, chain)]
        long = [page(30), page(30, True), page(20, True), page(30), page(30, True), page(30, True)]
        self.assertEqual(cut(long, 0, True), [(1, 3, 1, 80, True), (4, 6, 81, 170, False)])
        self.assertEqual(cut([page(30, i > 0) for i in range(9)], 130, True), [(1, 4, 1, 120, True), (5, 8, 121, 240, True), (9, 9, 241, 270, False)])
        self.assertEqual(cut([page(30), page(9)], 0, False), [(1, 2, 1, 39, False)])

    def test_so_far(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "batch").mkdir()
            (folder / "batch/01.yaml").write_text("works:\n  W1: {name: A, composer: X, opus_no: 5, mb: 7, parts: {W1.1: B, W1.2: C}}\n  W2: {name: D, composer: X}\n  W3: {name: E, composer: [X, Z], arranger: Q}\nrecordings:\n  R1:\n    name: Album\n    mb: 9\n    soloists: {P: violin}\n    tracks: {S1: W1.1, M1: W1.2}\n")
            (folder / "notes.md").write_text("Mind the gap")
            text = describe.so_far(folder, {"pages": [2, 3]})
            for line in ("parts. By X, if it", "W1 A | 5 | mb 7 | 2", "W3 E, by X, Z, arranged by Q | - | mb None | 0", "R1 Album | mb 9 | 01", "written: P\n", "start at W4, R2 and M2.", "Mind the gap"):
                self.assertIn(line, text)

    def test_odd_dates_and_genres_of_an_album(self):
        album = "    name: X\n    mb: none\n    album_artist: Y\n    released: 1993\n"
        def says(tracks):
            found = self.convert(("    recorded: 1973-02\n", album), ("{S1: W1.1.1, S2: [W1.1.1, W1.1.2], S3: W1.1.2}", tracks))[1]
            return [m for s, _, m in found if s == "warning" and ("reissue" in m or "later" in m or "genre" in m)]
        self.assertEqual(says("{S1: {plays: W1.1.1, recorded: 1953}, S2: {plays: W1.1.1, recorded: 1956}, S3: {plays: W1.1.2, recorded: 1954}}"), [])
        reissue, = says("{S1: {plays: W1.1.1, recorded: 1953}, S2: {plays: W1.1.1, recorded: 1956}, S3: {plays: W1.1.2, recorded: 1993}}")
        self.assertIn("S3 (1993): recorded 37 years or more after the rest", reissue)
        self.assertIn("S1 were recorded later", says("{R1.1: {recorded: 1994, tracks: {S1: W1.1.1}}, S2: {plays: W1.1.1, recorded: 1993}, S3: {plays: W1.1.2, recorded: 1993}}")[0])
        self.assertIn("Jazz, Pop", says("{S1: {plays: W1.1.1, recorded: 1993, genre: Pop}, S2: {plays: W1.1.1, recorded: 1993, genre: Jazz}, S3: {plays: W1.1.2, recorded: 1993}}")[0])

    def test_anchors(self):
        spec, problems, _ = self.convert(("works:", "shared:\n  p: &p {period: Modern, type: Symphony}\nworks:"),
                                         ("    type: Symphony\n    period: Late Romantic", "    <<: *p\n    period: Romantic"))
        self.assertEqual(problems, [])
        self.assertEqual(spec["works"][0]["tags"], ["type:Symphony", "period:Romantic"])


if __name__ == "__main__":
    unittest.main()
