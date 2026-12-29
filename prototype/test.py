"""Tests for schema.sql, and for the queries in query.py.

    python3 prototype/test.py        needs only the standard library, takes a few seconds
"""
import random, sqlite3, unittest
from pathlib import Path

from bench import Check, build, random_query
from query import App
from vocabulary import inheritable, load, new_id

TABLES = {"wrk": "work", "rec": "rec", "tag": "tag", "atr": "attr"}


class Library(unittest.TestCase):
    """A small library, filled in by hand."""

    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute("PRAGMA foreign_keys = ON")
        self.db.executescript((Path(__file__).parent / "schema.sql").read_text())
        self.id = {}
        for kind, name, *implies in (
            ["genre", "Classical"], ["type", "Symphony", "Classical"], ["type", "Choral Symphony", "Symphony"],
            [None, "Minor"], ["key", "C-sharp Minor", "Minor"], [None, "Live"], [None, "Album"], [None, "Compilation"],
            [None, "Austrian"], ["person", "Mahler"], ["person", "Swift"], ["person", "Solti"], ["group", "Chicago"]):
            self.add("tag", name, kind=kind, inheritable=inheritable(kind, name))
            for tag in implies:
                self.implies(name, tag)
        for name, on, kind, tag_kinds, single, down in (
            ("composer", "wrk", "tag", "person,group", 0, 1), ("composed", "wrk", "date", None, 1, 1),
            ("catalog_no", "wrk", "text", None, 0, 0), ("home key", "wrk", "tag", "key", 1, 0),
            ("conductor", "rec", "tag", "person", 0, 1), ("recorded", "rec", "date", None, 1, 1),
            ("album_artist", "rec", "tag", "person,group", 0, 0), ("released", "rec", "date", None, 1, 1),
            ("road trip", "rec", "number", None, 1, 0), ("born", "tag", "date", None, 1, 0)):
            self.add("atr", name, applies_to=on, kind=kind, tag_kinds=tag_kinds, single=single, inheritable=down)

        # Mahler 5: a studio rec with applause at the end, and a live one.
        self.add("wrk", "M5")
        for i, part in enumerate(("Trauermarsch", "Sturm")):
            self.add("wrk", part, parent_id=self.id["M5"], position=i)
        self.tag("M5", "composer", "Mahler")
        self.tag("M5", None, "Symphony")
        self.tag("M5", "composed", value="1902")
        self.tag("Trauermarsch", None, "C-sharp Minor")
        self.rec("M5 Solti", "1970-03", ["Trauermarsch"], ["Sturm"], [])
        self.tag("M5 Solti", "conductor", "Solti")
        self.rec("M5 live", "1960-05", ["Trauermarsch", "Sturm"])  # one file
        self.tag("M5 live", None, "Live")

        # Two editions of 1989 share files. Taylor's Version is a new recording of the same song.
        for song in ("Welcome", "Blank Space", "Wonderland"):
            self.add("wrk", song)
        for name, recorded, released, songs, files in (
            ("1989", "2014", "2014-10-27", ("Welcome", "Blank Space"), "1989"),
            ("1989 Deluxe", "2014", "2014-12", ("Welcome", "Blank Space", "Wonderland"), "1989"),
            ("1989 TV", "2023", "2023", ("Blank Space",), "1989 TV")):
            self.rec(name, recorded, *([song] for song in songs), files=files)
            self.tag(name, None, "Album")
            self.tag(name, None, "Swift")
            self.tag(name, "album_artist", "Swift")
            self.tag(name, "released", value=released)

    def add(self, node, name, **columns):
        if node == "tag":
            columns = {"inheritable": 1} | columns
        columns = {"id": new_id(node), "name": name} | columns
        self.id[name] = columns["id"]
        self.db.execute(f"INSERT INTO {TABLES[node]}({', '.join(columns)}) VALUES ({', '.join('?' * len(columns))})", [*columns.values()])

    def rec(self, name, date, *tracks, files=None, **columns):
        self.add("rec", name, **columns)
        if date:
            self.tag(name, "recorded", value=date)
        for i, works in enumerate(tracks):
            path = f"{files or name}/{i}"
            if not (asset := self.db.execute("SELECT id FROM asset WHERE path = ?", (path,)).fetchone()):
                asset = new_id("ast"),
                self.db.execute("INSERT INTO asset(id, path, mtime, blake3, title) VALUES (?, ?, 0, ?, '')", (*asset, path, bytes(32)))
            self.id[f"{name}/{i}"] = id = new_id("rec")
            self.db.execute("INSERT INTO rec(id, parent_id, position, asset_id) VALUES (?, ?, ?, ?)", (id, self.id[name], i, *asset))
            for j, work in enumerate(works):
                self.db.execute("INSERT INTO rec_work VALUES (?, ?, ?)", (id, j, self.id[work]))

    def implies(self, tag, implied):
        self.db.execute("INSERT INTO tag_implies VALUES (?, ?)", (self.id[tag], self.id[implied]))

    def tag(self, node, attr, tag=None, value=None):
        self.db.execute("INSERT INTO tagging(node_id, attr_id, tag_id, value) VALUES (?, ?, ?, ?)",
                        (self.id.get(node, node), attr and self.id[attr], tag and self.id[tag], value))

    def refused(self, why, *args, **kw):
        with self.assertRaisesRegex(sqlite3.IntegrityError, why, msg=(args, kw)):
            self.tag(*args, **kw)

    def tags(self, node):
        return {name for name, in self.db.execute(
            "SELECT name FROM tagging JOIN tag ON tag.id = tag_id WHERE node_id = ? AND attr_id IS NULL", (self.id[node],))}


class Schema(Library):
    def test_attr_rules(self):
        self.refused("does not apply", "M5 Solti", "composer", "Mahler")
        self.refused("does not accept", "Welcome", "composer", "Symphony")
        self.refused("does not accept", "Sturm", "home key", "Minor")  # has no kind
        self.refused("does not accept", "M5 Solti", "conductor", "Chicago")
        self.refused("wrong kind", "Welcome", "composer", value="Mahler")
        self.refused("wrong kind", "M5 live", "road trip", value="1")
        self.refused("wrong kind", "M5", "catalog_no", value=5)
        self.refused("single value", "M5", "composed", value="1903")
        self.refused("no such node", "wrk_gone", None, "Live")
        self.tag("M5", "composer", "Solti")  # not single
        self.tag("Mahler", "born", value="1860-07-07")  # tags are nodes too

    def test_dates(self):
        for bad in (1888, "88", "1970-3", "1970-13", "1970-02-30", "2023-02-29", "1970-03-", "abcd", "1970-03-26x"):
            self.refused("wrong kind", "Welcome", "composed", value=bad)
        for good in ("1970", "1970-03", "1970-03-26", "2024-02-29"):
            self.tag("Welcome", "composed", value=good)
            self.db.execute("DELETE FROM tagging WHERE node_id = ? AND value = ?", (self.id["Welcome"], good))

    def test_only_the_most_specific_tag_is_kept(self):
        self.refused("already tagged", "M5", None, "Symphony")
        self.refused("already tagged", "M5", None, "Classical")
        self.tag("M5", None, "Choral Symphony")
        self.assertEqual(self.tags("M5"), {"Choral Symphony"})

    def test_tags_cannot_go_in_circles(self):
        for tag, implied in (("Symphony", "Symphony"), ("Classical", "Choral Symphony")):
            with self.assertRaisesRegex(sqlite3.IntegrityError, "imply itself"):
                self.implies(tag, implied)

    def test_a_tag_on_a_tag_is_only_about_the_tag(self):
        self.tag("Mahler", None, "Austrian")
        self.assertEqual(self.tags("Mahler"), {"Austrian"})
        self.assertEqual(App(self.db).search({"v": 1, "where": IN({"_op": "TAG", "tag": self.id["Austrian"]})}), [])

    def test_names_are_unique_within_a_kind(self):
        self.add("tag", "Classical", kind="period")
        for kind, name in (("period", "Classical"), (None, "Live"), ("form", "Sonata Form")):
            with self.subTest(name=name), self.assertRaises(sqlite3.IntegrityError):
                self.add("tag", name, kind=kind)

    def test_vocabulary(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.execute("PRAGMA foreign_keys = ON")
        db.executescript((Path(__file__).parent / "schema.sql").read_text())
        load(db)
        implied = lambda kind, name: {n for n, in db.execute("""WITH RECURSIVE up(id) AS (
            SELECT id FROM tag WHERE kind IS ? AND name = ?
            UNION SELECT i.implies_id FROM up JOIN tag_implies i ON i.tag_id = up.id) SELECT name FROM up JOIN tag USING (id)""", (kind, name))}
        self.assertEqual(implied("type", "Symphony"), {"Symphony", "Classical"})
        self.assertEqual(implied("type", "Concerto"), {"Concerto"})
        self.assertEqual(implied("key", "E-flat Major"), {"E-flat Major", "Major"})
        self.assertEqual(implied("period", "Late Romantic"), {"Late Romantic", "Romantic"})

    def test_taggings_are_never_updated(self):
        with self.assertRaisesRegex(sqlite3.IntegrityError, "delete and insert"):
            self.db.execute("UPDATE tagging SET value = '1999' WHERE value = '1902'")
        self.db.execute("UPDATE tagging SET note = 'finished in Maiernigg' WHERE value = '1902'")  # a note is not a fact

    def test_deletes(self):
        self.tag("M5 live/0", "road trip", value=1)
        self.tag("M5 live/0", None, "Live")
        self.add("tag", "unused")
        self.tag("unused", "born", value="1900")
        self.db.execute("DELETE FROM tag WHERE id = ?", (self.id["unused"],))
        self.assertFalse(self.db.execute("SELECT 1 FROM tagging WHERE node_id = ?", (self.id["unused"],)).fetchall())
        count = lambda table: self.db.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
        recs, assets = count("rec"), count("asset")
        with self.assertRaises(sqlite3.IntegrityError):  # a track still plays it
            self.db.execute("DELETE FROM asset WHERE path = '1989/0'")
        self.db.execute("DELETE FROM rec WHERE id = ?", (self.id["M5 live"],))
        self.assertEqual((count("rec"), count("asset")), (recs - 2, assets))  # files stay
        self.assertFalse(self.db.execute("SELECT 1 FROM tagging WHERE node_id IN (?, ?)", (self.id["M5 live"], self.id["M5 live/0"])).fetchall())
        with self.assertRaises(sqlite3.IntegrityError):  # tracks still play it
            self.db.execute("DELETE FROM work WHERE id = ?", (self.id["M5"],))
        for table in ("rec", "work"):
            self.db.execute(f"DELETE FROM {table}")
        self.assertEqual((count("rec_work"), count("asset")), (0, assets))
        self.assertEqual(self.db.execute("SELECT count(*) FROM tagging WHERE node_id NOT GLOB 'tag_*'").fetchone()[0], 0)

    def test_recs(self):
        album = self.id["1989"]
        for why, columns in (("no name at the top", {}), ("no position", {"parent_id": album}), ("a position at the top", {"name": "x", "position": 1}),
                             ("the same position", {"parent_id": album, "position": 0}), ("no such file", {"name": "x", "asset_id": "ast_gone"})):
            with self.subTest(why), self.assertRaises(sqlite3.IntegrityError):
                self.add("rec", columns.pop("name", None), **columns)
        self.add("rec", None, parent_id=album, position=9)

    def test_files(self):
        add = lambda path, blake3: self.db.execute(
            "INSERT INTO asset(id, path, mtime, blake3, title) VALUES (?, ?, 0, ?, '')", (new_id("ast"), path, blake3))
        for path, blake3 in (("/a.m4a", bytes(32)), ("", bytes(32)), ("a.m4a", bytes(31)), ("M5 live/0", bytes(32))):
            with self.subTest(path=path, blake3=blake3), self.assertRaises(sqlite3.IntegrityError):
                add(path, blake3)
        add("a.m4a", bytes(32))  # two copies of a file are fine
        self.db.execute("UPDATE asset SET blake3 = NULL")  # not hashed yet
        asset, = self.db.execute("SELECT id FROM asset WHERE path = 'a.m4a'").fetchone()
        probe = lambda sql: self.db.execute(f"INSERT INTO asset_probe(asset_id, probe) VALUES (?, {sql})", (asset,))
        for bad in ("'{}'", "x'00ff'", "NULL"):  # text isn't JSONB
            with self.subTest(probe=bad), self.assertRaises(sqlite3.IntegrityError):
                probe(bad)
        probe("""jsonb('{"streams": [{"codec_name": "alac"}]}')""")
        self.assertEqual(self.db.execute("SELECT probe ->> '$.streams[0].codec_name' FROM asset_probe").fetchall(), [("alac",)])
        self.db.execute("DELETE FROM asset WHERE id = ?", (asset,))
        self.assertFalse(self.db.execute("SELECT 1 FROM asset_probe").fetchall())

    def test_playlists_are_json(self):
        self.db.execute("INSERT INTO playlist VALUES ('ply_1', 'x', '{}')")
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("INSERT INTO playlist VALUES ('ply_2', 'x', '{')")


def AND(*terms): return {"_op": "AND", "terms": list(terms)}
def OR(*terms): return {"_op": "OR", "terms": list(terms)}
def NOT(term): return {"_op": "NOT", "term": term}
def IN(*terms): return {"_op": "IN", "term": AND(*terms) if len(terms) > 1 else terms[0]}


class Queries(Library):
    def TAG(self, tag, attr=None):
        return {"_op": "TAG", "tag": self.id[tag]} | ({"attr": self.id[attr]} if attr else {})

    def ATTR(self, attr, cmp, value):
        return {"_op": "ATTR", "attr": self.id[attr], "cmp": cmp, "value": value}

    def NODE(self, name):
        return {"_op": "NODE", "id": self.id[name]}

    def finds(self, where, nodes, tracks=None, sort=None):
        """Check the nodes found, in any order, and what they play, in order."""
        app, check, name = App(self.db), Check(self.db), {id: name for name, id in self.id.items()}
        query = {"v": 1, "where": where} | ({"sort": sort} if sort else {})
        found = app.search(query)
        rows = app.flatten(found, sort)
        self.assertEqual({name[n] for n in found}, set(nodes))
        self.assertEqual(sorted(found), sorted(check.search(query)))
        self.assertEqual(rows, check.flatten(found, sort))
        if tracks is not None:
            self.assertEqual([name[row[2]] for row in rows], tracks)

    def test_the_biggest_match_is_found(self):
        mahler = IN(self.TAG("Mahler"))
        self.finds(mahler, ["M5"], ["M5 Solti/0", "M5 Solti/1", "M5 live/0"])
        self.finds(AND(mahler, IN(self.TAG("Minor"))), ["Trauermarsch"], ["M5 Solti/0", "M5 live/0"])
        self.finds(AND(mahler, NOT(IN(self.TAG("Live")))), ["M5 Solti/0", "M5 Solti/1"])  # not the applause
        self.finds(AND(mahler, IN(self.TAG("Live"))), ["M5 live"], ["M5 live/0"])
        self.finds(IN(self.TAG("Classical")), ["M5"])  # implied by symphony
        self.finds(IN(self.TAG("Solti")), ["M5 Solti"], ["M5 Solti/0", "M5 Solti/1", "M5 Solti/2"])
        self.finds(OR(), [], [])

    def test_albums_play_in_full(self):
        swift, first = self.TAG("Swift"), ["1989/0", "1989/1"]
        deluxe, tv = [f"1989 Deluxe/{i}" for i in range(3)], ["1989 TV/0"]
        self.finds(IN(swift), ["1989", "1989 Deluxe", "1989 TV"], first + deluxe + tv)
        self.finds(IN(swift), ["1989", "1989 Deluxe", "1989 TV"], tv + deluxe + first, sort=[{"attr": self.id["released"], "desc": True}])
        self.finds(IN(self.NODE("Blank Space")), ["Blank Space"], ["1989/1", "1989 Deluxe/1", "1989 TV/0"])

    def test_one_in_is_one_node_with_what_it_inherits(self):
        # The conductor is on the album, and the date on a part.
        self.add("rec", "Set")
        self.tag("Set", "conductor", "Solti")
        self.tag("Set", None, "Compilation")
        self.rec("Set A", "1985", ["Trauermarsch"], ["Sturm"], parent_id=self.id["Set"], position=0)
        self.rec("Set B", "1990", ["Sturm"], parent_id=self.id["Set"], position=1)
        solti, late, some = self.TAG("Solti", "conductor"), self.ATTR("recorded", "=", "1985"), self.TAG("Compilation")
        self.finds(IN(solti, late), ["Set A"], ["Set A/0", "Set A/1"])
        self.finds(IN(some, late), ["Set A"])  # on a compilation, and from 1985
        self.finds(IN(solti, NOT(late), some), ["Set B"])
        self.finds(IN(self.TAG("Symphony"), solti), [])  # a work isn't conducted
        self.finds(AND(IN(self.TAG("Symphony")), IN(solti)), ["Set", "M5 Solti/0", "M5 Solti/1"])
        self.finds(IN(self.TAG("Symphony"), self.TAG("Minor")), [])  # a symphony with a movement in minor
        self.tag("M5", None, "Live")
        self.finds(IN(self.TAG("Minor"), self.TAG("Live"), self.TAG("Mahler")), ["Trauermarsch"])

    def test_the_closest_date_counts(self):
        self.tag("1989 Deluxe/2", "recorded", value="2013")
        self.finds(IN(self.ATTR("recorded", "=", "2014")), ["1989", "1989 Deluxe/0", "1989 Deluxe/1"])
        self.finds(IN(self.ATTR("recorded", "=", "2013")), ["1989 Deluxe/2"])
        self.finds(IN({"_op": "HAS", "attr": self.id["recorded"]}, self.TAG("Album")), ["1989", "1989 Deluxe", "1989 TV"])

    def test_where_not_goes(self):
        self.add("wrk", "Ours")
        self.rec("Hits", "2014", ["Welcome"], ["Ours"])
        self.tag("Hits", None, "Compilation")
        self.tag("Hits/0", None, "Swift")
        swift, hits = self.TAG("Swift"), self.TAG("Compilation")
        self.finds(AND(IN(swift), NOT(IN(hits))), ["1989", "1989 Deluxe", "1989 TV"])
        # The track itself isn't tagged compilation, and that isn't inherited.
        self.finds(IN(swift, NOT(hits)), ["1989", "1989 Deluxe", "1989 TV", "Hits/0"])

    def test_part_of_a_date_is_a_period(self):
        for cmp, value, recs in (
            ("=", "1970", ["M5 Solti"]), ("=", "1970-03", ["M5 Solti"]), ("=", "1970-04", []), ("<=", "1960", ["M5 live"]),
            ("<", "1960-05", []), (">=", "2023", ["1989 TV"]), (">", "2014", ["1989 TV"]), (">", "2023", [])):
            with self.subTest(cmp=cmp, value=value):
                self.finds(IN(self.ATTR("recorded", cmp, value)), recs)

    def test_handmade_playlist(self):
        for node, n in (("1989 TV", 1), ("M5 Solti/1", 2), ("1989/0", 3)):
            self.tag(node, "road trip", value=n)
        attr = self.id["road trip"]
        self.finds(IN({"_op": "HAS", "attr": attr}), ["1989 TV", "M5 Solti/1", "1989/0"],
                   ["1989 TV/0", "M5 Solti/1", "1989/0"], sort=[{"attr": attr}])

    def test_refused(self):
        live = self.TAG("Live")
        for why, where in (
            ("say what to find", NOT(IN(live))), ("say what to find", AND()), ("say what to find", OR(IN(live), NOT(IN(live)))),
            ("outside IN", live), ("inside IN", IN(IN(live))),
            ("unknown id", AND(IN(live), NOT(IN({"_op": "TAG", "tag": "tag_gone"})))),
            ("unknown id", AND(IN(live), NOT(IN({"_op": "HAS", "attr": "atr_gone"})))),
            ("unknown id", AND(IN(live), NOT(IN({"_op": "NODE", "id": "wrk_gone"}))))):
            with self.subTest(where=where), self.assertRaisesRegex(ValueError, why):
                App(self.db).search({"v": 1, "where": where})

    def test_random_queries(self):
        db = build(1500, 20, 60)
        self.addCleanup(db.close)
        app, check, rnd = App(db), Check(db), random.Random(1)
        # Most tracks have no value of their own to sort by. Give some of them one.
        attr = check.ids["road trip"]
        for t in check.track:
            if rnd.random() < 0.2 and not any(a == attr for a, _, _ in check.taggings.get(t, ())):
                db.execute("INSERT INTO tagging(node_id, attr_id, value) VALUES (?, ?, ?)", (t, attr, rnd.randint(1, 50)))
        check, tracks = Check(db), check.track
        for _ in range(200):
            query = random_query(check, rnd, tracks)
            found = app.search(query)
            self.assertEqual(sorted(found), sorted(check.search(query)), query)
            self.assertEqual(app.flatten(found, query.get("sort")), check.flatten(found, query.get("sort")), query)


if __name__ == "__main__":
    unittest.main()
