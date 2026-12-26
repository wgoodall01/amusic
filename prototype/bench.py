"""Builds a large fake library, then times and checks queries on it.

    python3 prototype/bench.py [queries]        needs only the standard library

Every result, order included, is checked against Check, a slow evaluator in plain Python.
"""
import json, random, secrets, sqlite3, sys, time
from collections import defaultdict
from pathlib import Path

from query import DEFAULT_SORT, App
from vocabulary import new_id


class Check:
    """The same search, done the slow and obvious way."""

    def __init__(self, db):
        q = lambda s: db.execute(s).fetchall()
        self.work = {r[0]: r[1:] for r in q("SELECT id, parent_id, name FROM work")}
        self.rec, self.release = dict(q("SELECT id, name FROM rec")), dict(q("SELECT id, name FROM release"))
        self.track = {r[0]: r[1:] for r in q("SELECT id, rec_id, position FROM track ORDER BY rec_id, position")}
        self.files, self.plays, self.on, self.members = (defaultdict(list) for _ in range(4))
        for t, (r, _) in self.track.items():
            self.files[r].append(t)
        for t, c in q("SELECT track_id, work_id FROM track_work ORDER BY track_id, position"):
            self.plays[t].append(c)
        for x, r in q("SELECT release_id, rec_id FROM release_rec ORDER BY release_id, position"):
            self.on[r].append(x)
            self.members[x].append(r)
        self.tag = {id: sort or name for id, name, sort in q("SELECT id, name, sort_name FROM tag")}
        self.ids = dict(q("SELECT name, id FROM tag UNION ALL SELECT name, id FROM attr"))
        self.dates = {id for id, in q("SELECT id FROM attr WHERE kind = 'date'")}
        self.taggings = defaultdict(list)
        for n, a, t, v in q("SELECT node_id, attr_id, tag_id, value FROM tagging"):
            self.taggings[n].append((a, t, v))
        self.implications = defaultdict(list)
        for t, x in q("SELECT tag_id, implies_id FROM tag_implies"):
            self.implications[t].append(x)
        self.implied, self.facts_ = {}, {}
        self.nodes = [*self.work, *self.track, *self.rec, *self.release]
        self.parents, self.contents = defaultdict(list), defaultdict(list)
        for links in (((p, c) for c, (p, _) in self.work.items() if p), ((c, t) for t in self.plays for c in self.plays[t]),
                      ((r, t) for t, (r, _) in self.track.items()), ((x, r) for r in self.on for x in self.on[r])):
            for a, b in links:
                self.parents[b].append(a)
                self.contents[a].append(b)

    def above(self, c):
        return [c] + (self.above(self.work[c][0]) if self.work[c][0] else [])

    def implies(self, t):
        if t not in self.implied:
            self.implied[t] = {t}.union(*map(self.implies, self.implications[t]))
        return self.implied[t]

    def facts(self, node):
        if node not in self.facts_:
            self.facts_[node] = [(a, x, v) for a, t, v in self.taggings[node] for x in (self.implies(t) if t else [None])]
        return self.facts_[node]

    def compile(self, e):
        """A function from a node to true or false."""
        op = e["_op"]
        if op in ("AND", "OR"):
            terms, f = [self.compile(x) for x in e["terms"]], all if op == "AND" else any
            return lambda n: f(x(n) for x in terms)
        if op == "NOT":
            term = self.compile(e["term"])
            return lambda n: not term(n)
        if op == "IN":
            term, memo = self.compile(e["term"]), {}

            def inside(n):
                if n not in memo:
                    memo[n] = term(n) or any(map(inside, self.parents.get(n, ())))
                return memo[n]
            return inside
        if op == "NODE":
            return lambda n: n == e["id"]
        if op == "TAG":
            return lambda n: any(t == e["tag"] and e.get("attr") in (None, a) for a, t, _ in self.facts(n))
        compare = {"=": lambda v, w: v == w, "<": lambda v, w: v < w, ">": lambda v, w: v > w,
                   "<=": lambda v, w: v <= w, ">=": lambda v, w: v >= w}
        if e["attr"] in self.dates:  # part of a date stands for all of it
            compare |= {"=": lambda v, w: v.startswith(w), ">": lambda v, w: v > w and not v.startswith(w),
                        "<=": lambda v, w: v <= w or v.startswith(w)}
        return lambda n: any(a == e["attr"] and (op == "HAS" or compare[e["cmp"]](v, e["value"])) for a, _, v in self.facts(n))

    def search(self, query):
        where, memo = self.compile(query["where"]), {}

        def fits(n):
            if n not in memo:
                memo[n] = where(n) and all(map(fits, self.contents.get(n, ())))
            return memo[n]
        return [n for n in self.nodes if fits(n) and not any(map(fits, self.parents.get(n, ())))]

    def value(self, node, attr, desc):
        """What to sort by."""
        found = [self.tag[t] if t else v for a, t, v in self.taggings.get(node, ()) if a == attr]
        return (max if desc else min)(found) if found else None

    def flatten(self, nodes, sort=None):
        rows = []  # (keys, ties, what to play)
        keys = [({"rel": k["attr"], "rec": k["attr"]}, k.get("desc")) for k in sort or ()] or [
            ({kind: self.ids[name] for kind, name in k.items()}, False) for k in DEFAULT_SORT]
        releases = [n for n in nodes if n in self.release]
        for x in releases:
            ks = [self.value(x, a["rel"], d) for a, d in keys]
            rows += [(ks, (self.release[x], x, i, r, self.track[t][1]), (x, None, r, t))
                     for i, r in enumerate(self.members[x]) for t in self.files[r]]
        played = {r for x in releases for r in self.members[x]}
        inside, todo = set(), [n for n in nodes if n not in self.release]
        while todo:
            if (n := todo.pop()) not in inside:
                inside.add(n)
                todo += self.contents.get(n, ())
        for t in inside & self.track.keys():
            r, position = self.track[t]
            if r not in played:
                heard = [c for u in self.files[r] for c in self.plays.get(u, ())]
                w = self.above(heard[0])[-1] if heard else None
                ks = [next((v for n in (t, r, w) if (v := self.value(n, a["rec"], d)) is not None), None) for a, d in keys]
                rows.append((ks, (self.work[w][1] if w else "", w or "", self.rec[r], r, position), (None, w, r, t)))
        rows.sort(key=lambda row: tuple((isinstance(x, str), x) for x in row[1]))
        for n, (_, desc) in reversed([*enumerate(keys)]):
            some = [row for row in rows if row[0][n] is not None]
            rows = sorted(some, key=lambda row: row[0][n], reverse=bool(desc)) + [row for row in rows if row[0][n] is None]
        return [row[2] for row in rows]


def build(tracks=100_000, composers=500, artists=10_000):
    """Insert through the triggers, like a real import."""
    db = sqlite3.connect(":memory:")
    db.execute("PRAGMA foreign_keys = ON")
    db.execute("PRAGMA temp_store = MEMORY")  # else each trigger writes a temp file
    db.executescript((Path(__file__).parent / "schema.sql").read_text())
    rnd = random.Random(1)
    often_first = lambda xs: xs[int(len(xs) * rnd.random() ** 2.5)]
    tags = {}

    def tagging(node, attr, tag=None, value=None):
        db.execute("INSERT INTO tagging(node_id, attr_id, tag_id, value) VALUES (?, ?, ?, ?)", (node, attrs[attr] if attr else None, tag, value))

    def tag(name, *implies, kind=None, sort=None):
        tags[name] = id = new_id("tag")
        db.execute("INSERT INTO tag(id, kind, name, sort_name) VALUES (?, ?, ?, ?)", (id, kind, name, sort))
        for t in implies:
            db.execute("INSERT INTO tag_implies VALUES (?, ?)", (id, tags[t]))
        return id

    for t in ("minor", "major", "live", "studio", "mono", "album", "compilation", "christmas"):
        tag(t)
    for t in ("classical", "popular"):
        tag(t, kind="genre")
    for t in ("orchestral", "chamber", "vocal"):
        tag(t, "classical", kind="type")
    keys = [tag(f"{k} {m}", m, kind="key") for k in "C C# D Eb E F F# G Ab A Bb B".split() for m in ("minor", "major")]
    types = [tag(f"Type {i}", ("orchestral", "chamber", "vocal")[i % 3], kind="type") for i in range(60)]
    who = [tag(f"Composer {i}", kind="person", sort=f"{i * 7919 % composers:03}") for i in range(composers)]
    act = [tag(f"Artist {i}", kind="person" if i % 5 else "group") for i in range(artists)]
    attrs = {}
    for name, on, kind, tag_kinds, single in (
        ("composer", "wrk", "tag", "person,group", 0),
        ("opus_no", "wrk", "text", None, 0), ("composed", "wrk", "date", None, 1),
        ("recorded", "rec", "date", None, 1), ("released", "rel", "date", None, 1), ("road trip", "rec,trk", "number", None, 1),
        ("conductor", "rec", "tag", "person,group", 0), ("soloist", "rec", "tag", "person,group", 0),
        ("artist", "rel", "tag", "person,group", 0)):
        attrs[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, kind, tag_kinds, single) VALUES (?, ?, ?, ?, ?, ?)",
                   (attrs[name], name, on, kind, tag_kinds, single))

    def date(first, last):  # as much of it as is known
        return f"{rnd.randint(first, last)}-{rnd.randint(1, 12):02}-{rnd.randint(1, 28):02}"[:rnd.choice((4, 4, 7, 10))]

    roots = []
    classical = tracks * 3 // 4
    for w in range(classical * 15 // 100):
        root = new_id("wrk")
        db.execute("INSERT INTO work(id, name) VALUES (?, ?)", (root, f"Work {w}"))
        tagging(root, "composer", often_first(who))
        tagging(root, None, rnd.choice(types))
        tagging(root, None, rnd.choice(keys))
        tagging(root, "composed", value=date(1600, 1990))
        tagging(root, "opus_no", value=str(w))
        parts = []
        for i in range(rnd.randint(2, 7)):
            parts.append(new_id("wrk"))
            db.execute("INSERT INTO work(id, parent_id, position, name) VALUES (?, ?, ?, ?)", (parts[-1], root, i, f"Movement {i}"))
            tagging(parts[-1], None, rnd.choice(keys))
            if rnd.random() < 0.01:
                tagging(parts[-1], None, tags["christmas"])
        roots.append((root, parts))
    people = [a for i, a in enumerate(act) if i % 5]
    n = 0
    while n < classical:
        rec = new_id("rec")
        db.execute("INSERT INTO rec(id, name) VALUES (?, ?)", (rec, f"Recording {n}"))
        tagging(rec, "conductor", often_first(people))
        for i, a in enumerate({often_first(act) for _ in range(3)}):
            tagging(rec, "soloist" if i == 0 else None, a)
        tagging(rec, None, tags[rnd.choice(("live", "studio", "studio"))])
        tagging(rec, "recorded", value=date(1930, 2020))
        root, parts = often_first(roots)
        for i, work in enumerate([root] if rnd.random() < 0.1 else parts):  # some are a single file
            t = new_id("trk")
            db.execute("INSERT INTO track(id, rec_id, position, path, mtime, blake3, title) VALUES (?, ?, ?, ?, ?, ?, ?)", (t, rec, i, f"{t}.m4a", 0, secrets.token_bytes(32), f"File {i}"))
            for at, c in enumerate(parts if work == root else [work]):
                db.execute("INSERT INTO track_work VALUES (?, ?, ?)", (t, at, c))
            n += 1
        if rnd.random() < 0.02:
            t = new_id("trk")  # applause: plays nothing
            db.execute("INSERT INTO track(id, rec_id, position, path, mtime, blake3, title) VALUES (?, ?, 99, ?, ?, ?, 'Applause')", (t, rec, f"{t}.m4a", 0, secrets.token_bytes(32)))
        if rnd.random() < 0.01:
            tagging(rec, None, tags["christmas"])
        if rnd.random() < 0.01:
            tagging(rnd.choice((rec, t)), "road trip", value=rnd.randint(1, 50))

    def release(name, kind, year, recs, artist=None):
        id = new_id("rel")
        db.execute("INSERT INTO release(id, name) VALUES (?, ?)", (id, name))
        tagging(id, None, tags[kind])
        tagging(id, "released", value=date(year, year))
        if artist:
            tagging(id, "artist", artist)
        db.executemany("INSERT INTO release_rec VALUES (?, ?, ?)", [(id, i, r) for i, r in enumerate(recs)])

    songs, sung, albums = [], [], 0
    for i in range(tracks // 10):
        songs.append(new_id("wrk"))
        db.execute("INSERT INTO work(id, name) VALUES (?, ?)", (songs[-1], f"Song {i}"))
        tagging(songs[-1], "composer", often_first(who))
        tagging(songs[-1], None, tags["popular"])
        tagging(songs[-1], "composed", value=date(1920, 2020))
    while n < tracks:
        artist, year, recs = often_first(act), rnd.randint(1950, 2020), []
        for song in rnd.sample(songs, 12):
            recs.append(new_id("rec"))
            db.execute("INSERT INTO rec(id, name) VALUES (?, ?)", (recs[-1], f"Recording {n}"))
            tagging(recs[-1], None, artist)
            tagging(recs[-1], None, tags[rnd.choice(("live", "studio", "studio"))])
            tagging(recs[-1], "recorded", value=date(year, year))
            t = new_id("trk")
            db.execute("INSERT INTO track(id, rec_id, position, path, mtime, blake3, title) VALUES (?, ?, 0, ?, ?, ?, ?)", (t, recs[-1], f"{t}.m4a", 0, secrets.token_bytes(32), f"File {n}"))
            db.execute("INSERT INTO track_work VALUES (?, 1, ?)", (t, song))
            n += 1
        sung += recs
        albums += 1
        if rnd.random() < 0.9:  # some are on no release
            release(f"Album {albums}", "album", year, recs, artist)
        if rnd.random() < 0.2:
            release(f"Album {albums} (Deluxe)", "album", year + 1, recs + rnd.sample(sung[:-12] or [], min(3, len(sung) - 12)), artist)
        if rnd.random() < 0.2:
            release(f"Hits {albums}", "compilation", rnd.randint(1980, 2020), rnd.sample(sung, 12))
    db.commit()
    return db


def random_query(check, rnd, tracks):
    """Things that are true of some track, or of what contains it, combined at random."""
    around, todo = [], [rnd.choice(tracks)]
    while todo:
        around.append(todo.pop())
        todo += check.parents.get(around[-1], ())

    def cond(node):
        attr, tag, value = rnd.choice(check.facts(node) or [(None, None, None)])
        if not (attr or tag) or rnd.random() < 0.05:
            return {"_op": "NODE", "id": node}
        if attr and rnd.random() < 0.05:
            return {"_op": "HAS", "attr": attr}
        if tag:
            return {"_op": "TAG", "tag": tag} | ({"attr": attr} if attr and rnd.random() < 0.8 else {})
        if attr in check.dates:
            value = value[:rnd.choice((4, 7, 10))]
        return {"_op": "ATTR", "attr": attr, "cmp": rnd.choice(("=", "<=", ">=", ">", "<")), "value": value}

    def expr(depth, leaf):
        x = rnd.random()
        if depth and x < 0.35:
            return {"_op": rnd.choice(("AND", "OR")), "terms": [expr(depth - 1, leaf) for _ in range(rnd.randint(1, 3))]}
        return {"_op": "NOT", "term": expr(depth - 1, leaf)} if depth and x < 0.5 else leaf()

    def inside():
        node = rnd.choice(around)
        return {"_op": "IN", "term": expr(1, lambda: cond(node))}

    query = {"v": 1, "where": {"_op": "AND", "terms": [{"_op": "IN", "term": cond(rnd.choice(around))}] + [expr(2, inside) for _ in range(rnd.randint(0, 4))]}}
    if rnd.random() < 0.4:
        attrs = ("artist", "released", "soloist", "recorded", "composed", "opus_no", "road trip")
        query["sort"] = [{"attr": check.ids[a], "desc": rnd.random() < 0.5} for a in rnd.sample(attrs, rnd.randint(1, 2))]
    return query


def examples(id):
    tag = lambda tag, attr=None: {"_op": "TAG", "tag": id[tag]} | ({"attr": id[attr]} if attr else {})
    attr = lambda attr, cmp, value: {"_op": "ATTR", "attr": id[attr], "cmp": cmp, "value": value}
    has = lambda attr: {"_op": "HAS", "attr": id[attr]}
    no = lambda e: {"_op": "NOT", "term": e}
    both = lambda *terms: {"_op": "AND", "terms": list(terms)}
    either = lambda *terms: {"_op": "OR", "terms": list(terms)}
    in_ = lambda *terms: {"_op": "IN", "term": both(*terms) if len(terms) > 1 else terms[0]}
    all_in = lambda *terms: both(*map(in_, terms))
    out = {
        "one composer": in_(tag("Composer 20", "composer")),
        "one artist's albums": in_(tag("Artist 3", "artist"), tag("album")),
        "composer, minor, recorded after 1960, not live": both(
            in_(tag("Composer 5", "composer")), in_(tag("minor")), in_(attr("recorded", ">", "1960")), no(in_(tag("live")))),
        "artist, classical, studio": all_in(tag("Artist 40"), tag("classical"), tag("studio")),
        "composer 5 or 6, or conducted by artist 41": either(
            in_(tag("Composer 5", "composer")), in_(tag("Composer 6", "composer")), in_(tag("Artist 41", "conductor"))),
        "live, on a compilation released after 1990": both(in_(tag("live")), in_(tag("compilation"), attr("released", ">", "1990"))),
        "popular, not on any release": both(in_(tag("popular")), no(in_(has("released")))),
        "christmas, on a work or a rec": in_(tag("christmas")),
        "ten broad conditions": both(all_in(
            tag("classical"), tag("orchestral"), tag("minor"), has("composer"), attr("composed", ">", "1700"),
            attr("composed", "<", "1950"), has("conductor"), tag("studio"), attr("recorded", ">", "1950")), no(in_(tag("mono")))),
        "everything live": in_(tag("live")),
        "everything classical": in_(tag("classical")),
        "road trip, in its own order": in_(has("road trip")),
    }
    out = {name: {"v": 1, "where": e} for name, e in out.items()}
    out["road trip, in its own order"]["sort"] = [{"attr": id["road trip"]}]
    return out


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 40
    clock = time.perf_counter
    t = clock()
    db = build()
    taken = clock() - t
    size = {x: db.execute(f"SELECT count(*) FROM {x}").fetchone()[0] for x in ("track", "work", "rec", "release", "tag", "tagging")}
    print("built", ", ".join(f"{n:,} {x}s" for x, n in size.items()), f"in {taken:.0f}s")
    app, check, rnd = App(db), Check(db), random.Random(7)
    tracks = [r[0] for r in db.execute("SELECT id FROM track ORDER BY rowid")]

    def timed(query):
        t0 = clock()
        found = app.search(query)
        t1 = clock()
        rows = app.flatten(found, query.get("sort"))
        t2 = clock()
        assert sorted(found) == sorted(check.search(query)), f"wrong nodes: {json.dumps(query)}"
        assert rows == check.flatten(found, query.get("sort")), f"wrong order: {json.dumps(query)}"
        return (t2 - t0) * 1000, (t1 - t0) * 1000, (t2 - t1) * 1000, len(found), len(rows)

    print("  total  search flatten    nodes  tracks")
    for name, query in examples(check.ids).items():
        print("{:7.0f} {:7.0f} {:7.0f} {:8,} {:7,}  ".format(*timed(query)) + name)
    runs = sorted(timed(random_query(check, rnd, tracks))[0] for _ in range(count))
    at = lambda q: f"{runs[min(int(count * q), count - 1)]:.0f}"
    print(f"{count} random queries, all correct: median {at(.5)} ms, 95th percentile {at(.95)} ms, slowest {at(1)} ms; "
          f"{sum(ms < 1000 for ms in runs)} under a second")


if __name__ == "__main__":
    main()
