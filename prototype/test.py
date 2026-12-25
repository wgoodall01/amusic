"""Tests for schema.sql, and for the queries in query.py.

    python3 prototype/test.py        needs only the standard library, takes a few seconds
"""
import random, sqlite3, unittest
from pathlib import Path

from bench import Check, build, random_query
from query import App
from vocabulary import load, new_id

TABLES = {"cmp": "comp", "rec": "rec", "trk": "track", "rel": "release", "tag": "tag", "atr": "attr"}


class Library(unittest.TestCase):
    """A small library, filled in by hand."""

    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute("PRAGMA foreign_keys = ON")
        self.db.executescript((Path(__file__).parent / "schema.sql").read_text())
        self.id = {}
        for kind, name, *implies in (
            ["genre", "classical"], ["type", "symphony", "classical"], ["type", "choral symphony", "symphony"],
            [None, "minor"], ["key", "C-sharp minor", "minor"], [None, "live"], [None, "album"], [None, "compilation"],
            [None, "austrian"], ["person", "Mahler"], ["person", "Swift"], ["person", "Solti"], ["group", "Chicago"]):
            self.add("tag", name, kind=kind)
            for tag in implies:
                self.implies(name, tag)
        for name, on, kind, tag_kinds, single in (
            ("composer", "cmp", "tag", "person,group", 0), ("composed", "cmp", "date", None, 1),
            ("catalog_no", "cmp", "text", None, 0), ("home key", "cmp", "tag", "key", 1),
            ("conductor", "rec", "tag", "person", 0), ("recorded", "rec", "date", None, 1),
            ("artist", "rel", "tag", "person,group", 0), ("released", "rel", "date", None, 1),
            ("road trip", "rec,trk", "number", None, 1), ("born", "tag", "date", None, 1)):
            self.add("atr", name, applies_to=on, kind=kind, tag_kinds=tag_kinds, single=single)

        # Mahler 5: a studio rec with applause at the end, and a live one.
        self.add("cmp", "M5")
        for i, part in enumerate(("Trauermarsch", "Sturm")):
            self.add("cmp", part, parent_id=self.id["M5"], position=i)
        self.tag("M5", "composer", "Mahler")
        self.tag("M5", None, "symphony")
        self.tag("M5", "composed", value="1902")
        self.tag("Trauermarsch", None, "C-sharp minor")
        self.rec("Solti", "1970-03", ["Trauermarsch"], ["Sturm"], [], name="M5 Solti")
        self.tag("M5 Solti", "conductor", "Solti")
        self.rec("live", "1960-05", ["Trauermarsch", "Sturm"], name="M5 live")  # one file
        self.tag("M5 live", None, "live")

        # Two editions of 1989 share recs. Taylor's Version is a new rec of the same song.
        for song in ("Welcome", "Blank Space", "Wonderland"):
            self.add("cmp", song)
            self.rec("Swift", "2014", [song], name=song + " 2014")
        self.rec("Swift", "2023", ["Blank Space"], name="Blank Space TV")
        for name, date, *recs in (
            ("1989", "2014-10-27", "Welcome 2014", "Blank Space 2014"),
            ("1989 Deluxe", "2014-12", "Welcome 2014", "Blank Space 2014", "Wonderland 2014"),
            ("1989 TV", "2023", "Blank Space TV")):
            self.release(name, "album", date, *recs)
            self.tag(name, "artist", "Swift")

    def add(self, node, name, **columns):
        columns = {"id": new_id(node), "name": name} | columns
        self.id[name] = columns["id"]
        self.db.execute(f"INSERT INTO {TABLES[node]}({', '.join(columns)}) VALUES ({', '.join('?' * len(columns))})", [*columns.values()])

    def rec(self, who, date, *files, name):
        self.add("rec", name)
        self.tag(name, "recorded", value=date)
        for i, comps in enumerate(files):
            id = new_id("trk")
            self.id[f"{name}/{i}"] = id
            self.db.execute("INSERT INTO track(id, rec_id, position, path, mtime, blake3, title) VALUES (?, ?, ?, ?, 0, ?, '')", (id, self.id[name], i, f"{name}/{i}", bytes(32)))
            for j, comp in enumerate(comps):
                self.db.execute("INSERT INTO track_comp VALUES (?, ?, ?)", (id, j, self.id[comp]))

    def release(self, name, kind, date, *recs):
        self.add("rel", name)
        self.tag(name, None, kind)
        self.tag(name, "released", value=date)
        for i, rec in enumerate(recs):
            self.db.execute("INSERT INTO release_rec VALUES (?, ?, ?)", (self.id[name], i, self.id[rec]))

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
        self.refused("does not accept", "Welcome", "composer", "symphony")
        self.refused("does not accept", "Sturm", "home key", "minor")  # has no kind
        self.refused("does not accept", "M5 Solti", "conductor", "Chicago")
        self.refused("wrong kind", "Welcome", "composer", value="Mahler")
        self.refused("wrong kind", "M5 live", "road trip", value="1")
        self.refused("wrong kind", "M5", "catalog_no", value=5)
        self.refused("single value", "M5", "composed", value="1903")
        self.refused("no such node", "cmp_gone", None, "live")
        self.tag("M5", "composer", "Solti")  # not single
        self.tag("Mahler", "born", value="1860-07-07")  # tags are nodes too

    def test_dates(self):
        for bad in (1888, "88", "1970-3", "1970-13", "1970-02-30", "2023-02-29", "1970-03-", "abcd", "1970-03-26x"):
            self.refused("wrong kind", "Welcome", "composed", value=bad)
        for good in ("1970", "1970-03", "1970-03-26", "2024-02-29"):
            self.tag("Welcome", "composed", value=good)
            self.db.execute("DELETE FROM tagging WHERE node_id = ? AND value = ?", (self.id["Welcome"], good))

    def test_only_the_most_specific_tag_is_kept(self):
        self.refused("already tagged", "M5", None, "symphony")
        self.refused("already tagged", "M5", None, "classical")
        self.tag("M5", None, "choral symphony")
        self.assertEqual(self.tags("M5"), {"choral symphony"})

    def test_tags_cannot_go_in_circles(self):
        for tag, implied in (("symphony", "symphony"), ("classical", "choral symphony")):
            with self.assertRaisesRegex(sqlite3.IntegrityError, "imply itself"):
                self.implies(tag, implied)

    def test_a_tag_on_a_tag_is_only_about_the_tag(self):
        self.tag("Mahler", None, "austrian")
        self.assertEqual(self.tags("Mahler"), {"austrian"})
        self.assertEqual(App(self.db).search({"v": 1, "where": IN({"_op": "TAG", "tag": self.id["austrian"]})}), [])

    def test_names_are_unique_within_a_kind(self):
        self.add("tag", "classical", kind="period")
        for kind, name in (("period", "classical"), (None, "live"), ("form", "sonata form")):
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
        self.assertEqual(implied("type", "symphony"), {"symphony", "classical"})
        self.assertEqual(implied("type", "concerto"), {"concerto"})
        self.assertEqual(implied("key", "E-flat major"), {"E-flat major", "major"})
        self.assertEqual(implied("period", "late romantic"), {"late romantic", "romantic"})

    def test_taggings_are_never_updated(self):
        with self.assertRaisesRegex(sqlite3.IntegrityError, "delete and insert"):
            self.db.execute("UPDATE tagging SET value = '1999' WHERE value = '1902'")
        self.db.execute("UPDATE tagging SET note = 'finished in Maiernigg' WHERE value = '1902'")  # a note is not a fact

    def test_deletes(self):
        self.tag("M5 live/0", "road trip", value=1)
        self.tag("M5 live/0", None, "live")
        self.add("tag", "unused")
        self.tag("unused", "born", value="1900")
        self.db.execute("DELETE FROM tag WHERE id = ?", (self.id["unused"],))
        self.assertFalse(self.db.execute("SELECT 1 FROM tagging WHERE node_id = ?", (self.id["unused"],)).fetchall())
        self.db.execute("DELETE FROM release WHERE id = ?", (self.id["1989"],))
        self.db.execute("DELETE FROM rec WHERE id = ?", (self.id["Blank Space 2014"],))
        count = lambda table: self.db.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
        self.assertEqual((count("release"), count("release_rec"), count("rec")), (2, 3, 5))
        with self.assertRaises(sqlite3.IntegrityError):  # tracks still play it
            self.db.execute("DELETE FROM comp WHERE id = ?", (self.id["M5"],))
        self.db.execute("DELETE FROM track_comp")
        for table in ("rec", "release", "comp"):
            self.db.execute(f"DELETE FROM {table}")
        self.assertEqual(count("track"), 0)
        self.assertEqual(self.db.execute("SELECT count(*) FROM tagging WHERE node_id NOT GLOB 'tag_*'").fetchone()[0], 0)

    def test_files(self):
        add = lambda path, blake3: self.db.execute(
            "INSERT INTO track(id, rec_id, position, path, mtime, blake3, title) VALUES (?, ?, 99, ?, 0, ?, '')",
            (new_id("trk"), self.id["M5 live"], path, blake3))
        for path, blake3 in (("/a.m4a", bytes(32)), ("", bytes(32)), ("a.m4a", bytes(31)), ("M5 live/0", bytes(32))):
            with self.subTest(path=path, blake3=blake3), self.assertRaises(sqlite3.IntegrityError):
                add(path, blake3)
        add("a.m4a", bytes(32))  # two copies of a file are fine
        self.db.execute("UPDATE track SET blake3 = NULL")  # not hashed yet
        track = self.id["M5 live/0"]
        probe = lambda sql: self.db.execute(f"INSERT INTO track_probe(track_id, probe) VALUES (?, {sql})", (track,))
        for bad in ("'{}'", "x'00ff'", "NULL"):  # text isn't JSONB
            with self.subTest(probe=bad), self.assertRaises(sqlite3.IntegrityError):
                probe(bad)
        probe("""jsonb('{"streams": [{"codec_name": "alac"}]}')""")
        self.assertEqual(self.db.execute("SELECT probe ->> '$.streams[0].codec_name' FROM track_probe").fetchall(), [("alac",)])
        self.db.execute("DELETE FROM track WHERE id = ?", (track,))
        self.assertFalse(self.db.execute("SELECT 1 FROM track_probe").fetchall())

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
            self.assertEqual([name[row[3]] for row in rows], tracks)

    def test_the_biggest_match_is_found(self):
        mahler = IN(self.TAG("Mahler"))
        self.finds(mahler, ["M5"], ["M5 Solti/0", "M5 Solti/1", "M5 live/0"])
        self.finds(AND(mahler, IN(self.TAG("minor"))), ["Trauermarsch"], ["M5 Solti/0", "M5 live/0"])
        self.finds(AND(mahler, NOT(IN(self.TAG("live")))), ["M5 Solti/0", "M5 Solti/1"])
        self.finds(IN(self.TAG("classical")), ["M5"])  # implied by symphony
        self.finds(IN(self.TAG("Solti")), ["M5 Solti"], ["M5 Solti/0", "M5 Solti/1", "M5 Solti/2"])
        self.finds(OR(), [], [])

    def test_releases_play_in_full(self):
        swift, first, deluxe = self.TAG("Swift"), ["Welcome 2014/0", "Blank Space 2014/0"], ["Wonderland 2014/0"]
        self.finds(IN(swift), ["1989", "1989 Deluxe", "1989 TV"], first + first + deluxe + ["Blank Space TV/0"])
        self.finds(IN(swift), ["1989", "1989 Deluxe", "1989 TV"], ["Blank Space TV/0"] + first + deluxe + first,
                   sort=[{"attr": self.id["released"], "desc": True}])
        self.finds(IN(self.NODE("Blank Space")), ["Blank Space"], ["Blank Space 2014/0", "Blank Space TV/0"])

    def test_where_not_goes(self):
        self.release("Hits", "compilation", "2020", "Welcome 2014")
        swift, hits = self.TAG("Swift"), self.TAG("compilation")
        self.finds(IN(swift, NOT(hits)), ["1989", "1989 Deluxe", "1989 TV"])
        self.finds(AND(IN(swift), NOT(IN(hits))), ["1989 TV", "Blank Space 2014", "Wonderland 2014"])

    def test_one_in_is_one_container(self):
        a, b = self.TAG("album"), self.ATTR("recorded", "=", "2023")
        self.finds(IN(a, b), [])
        self.finds(AND(IN(a), IN(b)), ["Blank Space TV"])

    def test_part_of_a_date_is_a_period(self):
        for cmp, value, recs in (
            ("=", "1970", ["M5 Solti"]), ("=", "1970-03", ["M5 Solti"]), ("=", "1970-04", []), ("<=", "1960", ["M5 live"]),
            ("<", "1960-05", []), (">=", "2023", ["Blank Space TV"]), (">", "2014", ["Blank Space TV"]), (">", "2023", [])):
            with self.subTest(cmp=cmp, value=value):
                self.finds(IN(self.ATTR("recorded", cmp, value)), recs)

    def test_handmade_playlist(self):
        for node, n in (("Blank Space TV", 1), ("M5 Solti/1", 2), ("Welcome 2014", 3)):
            self.tag(node, "road trip", value=n)
        attr = self.id["road trip"]
        self.finds(IN({"_op": "HAS", "attr": attr}), ["Blank Space TV", "M5 Solti/1", "Welcome 2014"],
                   ["Blank Space TV/0", "M5 Solti/1", "Welcome 2014/0"], sort=[{"attr": attr}])

    def test_refused(self):
        live = self.TAG("live")
        for why, where in (
            ("say what to find", NOT(IN(live))), ("say what to find", AND()), ("say what to find", OR(IN(live), NOT(IN(live)))),
            ("outside IN", live), ("inside IN", IN(IN(live))),
            ("unknown id", AND(IN(live), NOT(IN({"_op": "TAG", "tag": "tag_gone"})))),
            ("unknown id", AND(IN(live), NOT(IN({"_op": "HAS", "attr": "atr_gone"})))),
            ("unknown id", AND(IN(live), NOT(IN({"_op": "NODE", "id": "cmp_gone"}))))):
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
        check, tracks = Check(db), list(check.track)
        for _ in range(200):
            query = random_query(check, rnd, tracks)
            found = app.search(query)
            self.assertEqual(sorted(found), sorted(check.search(query)), query)
            self.assertEqual(app.flatten(found, query.get("sort")), check.flatten(found, query.get("sort")), query)


if __name__ == "__main__":
    unittest.main()
