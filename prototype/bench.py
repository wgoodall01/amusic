"""Builds a large fake library, then times and checks queries on it.

    python3 prototype/bench.py [queries]        needs only the standard library

Every result, order included, is checked against Check, a slow evaluator in plain Python.
"""
import json, random, secrets, sqlite3, sys, time
from collections import defaultdict
from pathlib import Path

from query import DEFAULT_SORT, App
from vocabulary import inheritable, new_id


class Check:
    """The same search, done the slow and obvious way."""

    def __init__(self, db):
        q = lambda s: db.execute(s).fetchall()
        self.name = dict(q("SELECT id, name FROM work UNION ALL SELECT id, name FROM rec"))
        self.up = dict(q("SELECT id, parent_id FROM work UNION ALL SELECT id, parent_id FROM rec"))
        self.position = dict(q("SELECT id, position FROM rec"))
        self.track = [id for id, in q("SELECT id FROM rec WHERE asset_id IS NOT NULL")]
        self.plays, self.children, self.played = defaultdict(list), defaultdict(list), defaultdict(list)
        for t, w in q("SELECT rec_id, work_id FROM rec_work ORDER BY rec_id, position"):
            self.plays[t].append(w)
            self.played[w].append(t)
        for id, parent in q("SELECT id, parent_id FROM work UNION ALL SELECT id, parent_id FROM rec ORDER BY 1"):
            if parent:
                self.children[parent].append(id)
        for id, some in self.children.items():
            if id[:3] == "rec":
                some.sort(key=self.position.get)
        self.tag = {id: sort or name for id, name, sort in q("SELECT id, name, sort_name FROM tag")}
        self.ids = dict(q("SELECT name, id FROM tag UNION ALL SELECT name, id FROM attr"))
        self.dates = {id for id, in q("SELECT id FROM attr WHERE kind = 'date'")}
        self.single = {id for id, in q("SELECT id FROM attr WHERE single")}
        self.down = {id for id, in q("SELECT id FROM tag WHERE inheritable UNION ALL SELECT id FROM attr WHERE inheritable")}
        self.taggings = defaultdict(list)
        for n, a, t, v in q("SELECT node_id, attr_id, tag_id, value FROM tagging"):
            self.taggings[n].append((a, t, v))
        self.implications = defaultdict(list)
        for t, x in q("SELECT tag_id, implies_id FROM tag_implies"):
            self.implications[t].append(x)
        self.implied, self.inherited_ = {}, {}

    def above(self, node):
        """The node, and all that is above it in its own tree."""
        return [node] + (self.above(self.up[node]) if self.up[node] else [])

    def implies(self, t):
        if t not in self.implied:
            self.implied[t] = {t}.union(*map(self.implies, self.implications[t]))
        return self.implied[t]

    def facts(self, taggings):
        return [(a, x, v) for a, t, v in taggings for x in (self.implies(t) if t else [None])]

    def inherited(self, node):
        """The inheritable taggings that reach a node, its own included."""
        if node not in self.inherited_:
            own = [g for g in self.taggings.get(node, ()) if (g[0] or g[1]) in self.down]
            said = {a for a, _, _ in own}
            self.inherited_[node] = own + [g for g in (self.inherited(self.up[node]) if self.up[node] else ())
                                          if g[0] not in self.single or g[0] not in said]
        return self.inherited_[node]

    def known(self, at, node):
        """What is known at one of the nodes above this one: see query.Search."""
        return self.facts([g for g in self.taggings.get(at, ()) if (g[0] or g[1]) not in self.down] + self.inherited(node))

    def compile(self, e):
        """A function to true or false: of a node, or inside IN, of a node above it and what is known there."""
        op = e["_op"]
        if op in ("AND", "OR"):
            terms, f = [self.compile(x) for x in e["terms"]], all if op == "AND" else any
            return lambda *n: f(x(*n) for x in terms)
        if op == "NOT":
            term = self.compile(e["term"])
            return lambda *n: not term(*n)
        if op == "IN":
            term, memo = self.compile(e["term"]), {}

            def inside(n):
                if n not in memo:
                    memo[n] = any(term(at, self.known(at, n)) for at in self.above(n)) or any(map(inside, self.plays.get(n, ())))
                return memo[n]
            return inside
        if op == "NODE":
            return lambda n, _: n == e["id"]
        if op == "TAG":
            return lambda _, facts: any(t == e["tag"] and e.get("attr") in (None, a) for a, t, _ in facts)
        compare = {"=": lambda v, w: v == w, "<": lambda v, w: v < w, ">": lambda v, w: v > w,
                   "<=": lambda v, w: v <= w, ">=": lambda v, w: v >= w}
        if e["attr"] in self.dates:  # part of a date stands for all of it
            compare |= {"=": lambda v, w: v.startswith(w), ">": lambda v, w: v > w and not v.startswith(w),
                        "<=": lambda v, w: v <= w or v.startswith(w)}
        return lambda _, facts: any(a == e["attr"] and (op == "HAS" or compare[e["cmp"]](v, e["value"])) for a, _, v in facts)

    def search(self, query):
        where, memo = self.compile(query["where"]), {}
        hits = {t for t in self.track if where(t)}

        def fits(n):
            if n not in memo:
                inside = self.children.get(n, [])
                memo[n] = (where(n) and all(map(fits, inside)) and hits.issuperset(self.played.get(n, ())) if n[:3] == "wrk" else
                           n in hits or bool(inside) and all(map(fits, inside)))
            return memo[n]
        works = [n for n in self.up if n[:3] == "wrk" and fits(n) and not (self.up[n] and fits(self.up[n]))]
        shown = {n for t in hits if not any(map(fits, self.plays.get(t, ()))) for n in self.above(t)}
        return works + [n for n in shown if fits(n) and not (self.up[n] and fits(self.up[n]))]

    def value(self, nodes, attr, desc):
        """What to sort by: from the first of these that has it."""
        for node in nodes:
            if found := [self.tag[t] if t else v for a, t, v in self.taggings.get(node, ()) if a == attr]:
                return (max if desc else min)(found)

    def tracks(self, rec):
        return [t for c in self.children[rec] for t in self.tracks(c)] if rec in self.children else [rec]

    def flatten(self, nodes, sort=None):
        rows, done, tracks = [], set(), set(self.track)  # (keys, ties, what to play)
        keys = [((k["attr"],), k.get("desc")) for k in sort or ()] or [([self.ids[a] for a in names], False) for names in DEFAULT_SORT]

        def sorting(rec, plays, attrs, desc):
            nodes = self.above(rec) + (self.above(plays[0]) if plays else [])
            return next((v for a in attrs if (v := self.value(nodes, a, desc)) is not None), None)
        for x in nodes:
            if x[:3] == "rec" and x not in tracks:
                inside = self.tracks(x)
                plays = [w for t in inside for w in self.plays.get(t, ())]
                ks = [sorting(x, plays, attrs, d) for attrs, d in keys]
                rows += [(ks, (self.name[x] or "", x, "", "", i), (None, x, t)) for i, t in enumerate(inside)]
                done.update(inside)
        todo, inside = [n for n in nodes if n[:3] == "wrk" or n in tracks], set()
        while todo:
            if (n := todo.pop()) not in inside:
                inside.add(n)
                todo += self.children.get(n, []) + self.played.get(n, [])
        for t in (inside & tracks) - done:
            plays, path = self.plays.get(t, ()), self.above(t)[::-1]
            work = self.above(plays[0])[-1] if plays else None
            ties = (self.name[work] if work else "", work or "", self.name[path[0]], path[0], [self.position[r] for r in path[1:]])
            rows.append(([sorting(t, plays, attrs[-1:], d) for attrs, d in keys], ties, (work, self.up[t] or t, t)))
        rows.sort(key=lambda row: row[1])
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
        db.execute("INSERT INTO tag(id, kind, name, sort_name, inheritable) VALUES (?, ?, ?, ?, ?)", (id, kind, name, sort, inheritable(kind, name)))
        for t in implies:
            db.execute("INSERT INTO tag_implies VALUES (?, ?)", (id, tags[t]))
        return id

    for t in ("Minor", "Major", "Live", "Studio", "Mono", "Album", "Compilation", "Christmas"):
        tag(t)
    for t in ("Classical", "Popular"):
        tag(t, kind="genre")
    for t in ("Orchestral", "Chamber", "Vocal"):
        tag(t, "Classical", kind="type")
    keys = [tag(f"{k} {m}", m, kind="key") for k in "C C# D Eb E F F# G Ab A Bb B".split() for m in ("Minor", "Major")]
    types = [tag(f"Type {i}", ("Orchestral", "Chamber", "Vocal")[i % 3], kind="type") for i in range(60)]
    who = [tag(f"Composer {i}", kind="person", sort=f"{i * 7919 % composers:03}") for i in range(composers)]
    act = [tag(f"Artist {i}", kind="person" if i % 5 else "group") for i in range(artists)]
    attrs = {}
    for name, on, kind, tag_kinds, single, down in (
        ("composer", "wrk", "tag", "person,group", 0, 1),
        ("opus_no", "wrk", "text", None, 0, 0), ("composed", "wrk", "date", None, 1, 1),
        ("recorded", "rec", "date", None, 1, 1), ("released", "rec", "date", None, 1, 1), ("road trip", "rec", "number", None, 1, 0),
        ("conductor", "rec", "tag", "person,group", 0, 1), ("soloist", "rec", "tag", "person,group", 0, 1),
        ("engineer", "rec", "tag", "person", 1, 1),  # a closer one hides the one above
        ("album_artist", "rec", "tag", "person,group", 0, 0)):
        attrs[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, kind, tag_kinds, single, inheritable) VALUES (?, ?, ?, ?, ?, ?, ?)",
                   (attrs[name], name, on, kind, tag_kinds, single, down))

    def date(first, last):  # as much of it as is known
        return f"{rnd.randint(first, last)}-{rnd.randint(1, 12):02}-{rnd.randint(1, 28):02}"[:rnd.choice((4, 4, 7, 10))]

    def rec(parent=None, position=None, name=None):
        id = new_id("rec")
        db.execute("INSERT INTO rec(id, parent_id, position, name) VALUES (?, ?, ?, ?)", (id, parent, position, name))
        return id

    def track(parent, position, works=(), asset=None):
        if not asset:
            asset = new_id("ast")
            db.execute("INSERT INTO asset(id, path, mtime, blake3, title) VALUES (?, ?, 0, ?, 'File')", (asset, f"{asset}.m4a", secrets.token_bytes(32)))
        id = new_id("rec")
        db.execute("INSERT INTO rec(id, parent_id, position, asset_id) VALUES (?, ?, ?, ?)", (id, parent, position, asset))
        db.executemany("INSERT INTO rec_work VALUES (?, ?, ?)", [(id, i, w) for i, w in enumerate(works)])
        return id, asset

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
                tagging(parts[-1], None, tags["Christmas"])
            if rnd.random() < 0.01:
                tagging(parts[-1], "composer", often_first(who))
                tagging(parts[-1], "composed", value=date(1600, 1990))
        roots.append((root, parts))
    people = [a for i, a in enumerate(act) if i % 5]
    n = 0

    def performers(node):
        tagging(node, "conductor", often_first(people))
        for i, a in enumerate({often_first(act) for _ in range(3)}):
            tagging(node, "soloist" if i == 0 else None, a)
        tagging(node, None, tags[rnd.choice(("Live", "Studio", "Studio"))])
        tagging(node, "recorded", value=date(1930, 2020))

    while n < classical:
        # An album of one to three works. Who plays is on the album, or on a part for each work.
        works, year = [often_first(roots) for _ in range(rnd.choice((1, 1, 2, 3)))], rnd.randint(1950, 2020)
        shared = len(works) == 1 or rnd.random() < 0.4
        box = rec(name=f"Box {n}") if rnd.random() < 0.05 else None
        album = rec(box, box and 0, f"Album {n}")
        tagging(box or album, "released", value=date(year, year))
        tagging(album, None, tags["Album"])
        if rnd.random() < 0.3:
            tagging(album, "album_artist", often_first(act))
        if rnd.random() < 0.3:
            tagging(album, "engineer", often_first(people))
        if shared:
            performers(album)
        at = 0
        for p, (root, parts) in enumerate(works):
            part = album if shared else rec(album, p)
            if not shared:
                performers(part)
            for some in [parts] if rnd.random() < 0.1 else [[w] for w in parts]:  # some are a single file
                t, _ = track(part, at, some)
                at += 1
                n += 1
                if rnd.random() < 0.02:
                    tagging(t, "soloist", often_first(act))
                if rnd.random() < 0.02:
                    tagging(t, "recorded", value=date(1930, 2020))
                if rnd.random() < 0.01:
                    tagging(t, "engineer", often_first(people))
            if rnd.random() < 0.02:
                track(part, at)  # applause: plays nothing
                at += 1
        if rnd.random() < 0.01:
            tagging(album, None, tags["Christmas"])
        if rnd.random() < 0.02:
            tagging(rnd.choice((album, t)), "road trip", value=rnd.randint(1, 50))

    songs, sung, albums = [], [], 0
    for i in range(tracks // 10):
        songs.append(new_id("wrk"))
        db.execute("INSERT INTO work(id, name) VALUES (?, ?)", (songs[-1], f"Song {i}"))
        tagging(songs[-1], "composer", often_first(who))
        tagging(songs[-1], None, tags["Popular"])
        tagging(songs[-1], "composed", value=date(1920, 2020))

    def release(name, kind, year, files, artist=None):
        id = rec(name=name)
        tagging(id, None, tags[kind])
        tagging(id, "released", value=date(year, year))
        if artist:
            for attr in ("album_artist", None):
                tagging(id, attr, artist)
            tagging(id, "recorded", value=str(year))
        for i, (song, by, asset) in enumerate(files):
            t, asset = track(id, i, [song], asset)
            if not artist:
                tagging(t, None, by)
            elif rnd.random() < 0.05:
                tagging(t, "recorded", value=str(year - 1))
            if artist:
                sung.append((song, by, asset))
        return len(files)

    while n < tracks:
        artist, year = often_first(act), rnd.randint(1950, 2020)
        files = [(song, artist, None) for song in rnd.sample(songs, 12)]
        albums += 1
        if rnd.random() < 0.9:
            n += release(f"Album {albums}", "Album", year, files, artist)
        else:  # a song that belongs to nothing
            asset, single = new_id("ast"), new_id("rec")
            db.execute("INSERT INTO asset(id, path, mtime, title) VALUES (?, ?, 0, 'File')", (asset, f"{asset}.m4a"))
            db.execute("INSERT INTO rec(id, name, asset_id) VALUES (?, ?, ?)", (single, f"Single {albums}", asset))
            db.execute("INSERT INTO rec_work VALUES (?, 0, ?)", (single, files[0][0]))
            tagging(single, None, artist)
            n += 1
        if rnd.random() < 0.2 and len(sung) > 12:  # with the same files
            n += release(f"Hits {albums}", "Compilation", rnd.randint(1980, 2020), rnd.sample(sung, 12))
    db.commit()
    return db


def random_query(check, rnd, tracks):
    """Things that are true of some track, or of what contains it, combined at random."""
    around, todo = [], [rnd.choice(tracks)]
    while todo:
        around.append(todo.pop())
        todo += [x for x in (check.up[around[-1]], *check.plays.get(around[-1], ())) if x]

    def cond(node):
        attr, tag, value = rnd.choice(check.facts(check.taggings.get(node, ()) if rnd.random() < 0.5 else check.inherited(node)) or [(None, None, None)])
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
        attrs = ("album_artist", "released", "engineer", "soloist", "recorded", "composed", "opus_no", "road trip")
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
        "one artist's albums": in_(tag("Artist 3", "album_artist"), tag("Album")),
        "composer, minor, recorded after 1960, not live": both(
            in_(tag("Composer 5", "composer")), in_(tag("Minor")), in_(attr("recorded", ">", "1960")), no(in_(tag("Live")))),
        "artist, classical, studio": all_in(tag("Artist 40"), tag("Classical"), tag("Studio")),
        "composer 5 or 6, or conducted by artist 41": either(
            in_(tag("Composer 5", "composer")), in_(tag("Composer 6", "composer")), in_(tag("Artist 41", "conductor"))),
        "popular, on a compilation released after 1990": both(in_(tag("Popular")), in_(tag("Compilation"), attr("released", ">", "1990"))),
        "popular, not on any album": both(in_(tag("Popular")), no(in_(has("released")))),
        "conducted by, on a date from below": in_(tag("Artist 41", "conductor"), attr("recorded", ">", "1990")),
        "recorded in one year": in_(attr("recorded", "=", "1966")),
        "christmas, on a work or a rec": in_(tag("Christmas")),
        "ten broad conditions": both(all_in(
            tag("Classical"), tag("Orchestral"), tag("Minor"), has("composer"), attr("composed", ">", "1700"),
            attr("composed", "<", "1950"), has("conductor"), tag("Studio"), attr("recorded", ">", "1950")), no(in_(tag("Mono")))),
        "everything live": in_(tag("Live")),
        "everything classical": in_(tag("Classical")),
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
    size = {x: db.execute(f"SELECT count(*) FROM {x}").fetchone()[0] for x in ("asset", "work", "rec", "tag", "tagging")}
    print("built", ", ".join(f"{n:,} {x}s" for x, n in size.items()), f"in {taken:.0f}s")
    app, check, rnd = App(db), Check(db), random.Random(7)
    tracks = check.track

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
