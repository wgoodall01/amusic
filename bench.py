"""Builds a large fake library, then times and checks queries on it.

    python3 bench.py [queries]        needs only the standard library

App is the reference for turning a query (see README) into SQL. Every result, order
included, is checked against Check, a slow evaluator in plain Python.
"""
import json, random, secrets, sqlite3, sys, time
from collections import defaultdict
from pathlib import Path

ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"

# What contains what: table, kind and id of the container, kind and id of the content.
LINKS = (("comp", "cmp", "parent_id", "cmp", "id"), ("track_comp", "cmp", "comp_id", "trk", "track_id"),
         ("track", "rec", "rec_id", "trk", "id"), ("release_rec", "rel", "release_id", "rec", "rec_id"))
DEFAULT_SORT = ({"rel": "artist", "rec": "composer"}, {"rel": "released", "rec": "composed"})


def base62(n):
    out = ""
    for _ in range(8):
        n, r = divmod(n, 62)
        out = ALPHABET[r] + out
    return out


def new_id(kind):
    return f"{kind}_{base62(time.time_ns() // 10**6)}{base62(secrets.randbelow(62**8))}"



def walk(name, start, down=True):
    """A CTE of the start nodes and all they contain, or all that contain them. One arm per
    link: SQLite can't inline a UNION view into a recursive query."""
    arms = "".join(
        f" UNION SELECT e.{to} FROM {name} d CROSS JOIN {table} e ON e.{at} = d.id WHERE d.id GLOB '{kind}_*' AND e.{to} IS NOT NULL"
        for table, k1, a, k2, b in LINKS for kind, at, to in [(k1, a, b) if down else (k2, b, a)])
    return f"{name}(id) AS MATERIALIZED ({start}{arms})"


class App:
    """Keeps nothing between queries: the database is the only copy."""

    def __init__(self, db):
        self.db = db

    def expand(self, tag):
        """This tag and every tag that implies it."""
        return [r[0] for r in self.db.execute("""WITH RECURSIVE t(id) AS (SELECT ? UNION
            SELECT i.tag_id FROM t CROSS JOIN tag_implies i ON i.implies_id = t.id) SELECT id FROM t""", (tag,))]

    def search(self, query):
        """The biggest nodes that match, along with everything inside them."""
        return [r[0] for r in self.db.execute(*Search(self, query).sql())]

    def flatten(self, nodes, sort=None):
        """What to play, in order: rows of (release, work, rec, track)."""
        return self.db.execute(*self.flatten_sql(nodes, sort)).fetchall()

    def flatten_sql(self, nodes, sort):
        attrs = {name: (id, on) for id, name, on in self.db.execute("SELECT id, name, applies_to FROM attr")}
        on = dict(attrs.values())
        keys = [({"rel": k["attr"], "rec": k["attr"]}, k.get("desc")) for k in sort or ()] or [
            ({kind: attrs[name][0] for kind, name in k.items()}, False) for k in DEFAULT_SORT]
        params = [json.dumps(nodes)]

        def value(node, kind, attr, desc):
            if kind not in on[attr]:
                return "NULL"
            params.append(attr)
            return (f"(SELECT {'max' if desc else 'min'}(coalesce(v.sort_name, v.name, g.value)) FROM tagging g "
                    f"LEFT JOIN tag v ON v.id = g.tag_id WHERE g.node_id = {node} AND g.attr_id = ?{len(params)})")

        columns = lambda f: "".join(f", {f(*k)} AS k{n}" for n, k in enumerate(keys))
        rel = columns(lambda a, d: value("r.id", "rel", a["rel"], d))
        rec = columns(lambda a, d: f"coalesce({value('r.rec_id', 'rec', a['rec'], d)}, {value('w.id', 'cmp', a['rec'], d)})")
        trk = columns(lambda a, d: value("t.id", "trk", a["rec"], d))
        ks = range(len(keys))
        return f"""WITH RECURSIVE found(id) AS MATERIALIZED (SELECT value FROM json_each(?1)),
            {walk("inside", "SELECT id FROM found WHERE id NOT GLOB 'rel_*'")},
            album AS MATERIALIZED (SELECT r.id, r.name{rel} FROM found CROSS JOIN release r ON r.id = found.id),
            on_album(id) AS MATERIALIZED (SELECT rr.rec_id FROM album CROSS JOIN release_rec rr ON rr.release_id = album.id),
            loose AS MATERIALIZED (SELECT t.id, t.rec_id, t.position{trk} FROM inside CROSS JOIN track t ON t.id = inside.id
                WHERE t.rec_id NOT IN on_album),
            first(rec_id, id, parent_id, name) AS (
                SELECT r.rec_id, c.id, c.parent_id, c.name FROM (SELECT DISTINCT rec_id FROM loose) r
                CROSS JOIN comp c ON c.id = (
                    SELECT tc.comp_id FROM track t CROSS JOIN track_comp tc ON tc.track_id = t.id
                    WHERE t.rec_id = r.rec_id ORDER BY t.position, tc.position LIMIT 1)
                UNION ALL SELECT f.rec_id, c.id, c.parent_id, c.name FROM first f CROSS JOIN comp c ON c.id = f.parent_id),
            filed AS MATERIALIZED (SELECT r.rec_id, w.id, w.name{rec} FROM (SELECT DISTINCT rec_id FROM loose) r
                LEFT JOIN first w ON w.rec_id = r.rec_id AND w.parent_id IS NULL)
            SELECT release_id, work_id, rec_id, id FROM (
                SELECT a.id AS release_id, NULL AS work_id, t.rec_id, t.id, a.name AS n1, a.id AS n2, rr.position AS n3, t.position
                    {"".join(f", a.k{n} AS k{n}" for n in ks)}
                FROM album a CROSS JOIN release_rec rr ON rr.release_id = a.id CROSS JOIN track t ON t.rec_id = rr.rec_id
                UNION ALL SELECT NULL, f.id, l.rec_id, l.id, f.name, f.id, rec.name, l.position
                    {"".join(f", coalesce(l.k{n}, f.k{n})" for n in ks)}
                FROM loose l JOIN filed f ON f.rec_id = l.rec_id JOIN rec ON rec.id = l.rec_id)
            ORDER BY {"".join(f"k{n} {'DESC' if d else 'ASC'} NULLS LAST, " for n, (_, d) in enumerate(keys))}
                n1, n2, n3, rec_id, position""", params


class Search:
    """The SQL for one query."""

    def __init__(self, app, query):
        assert query["v"] == 1
        self.app, self.db, self.where = app, app.db, query["where"]
        self.params, self.sets, self.tags = [], {}, {}

    def param(self, v):
        self.params.append(v)
        return f"?{len(self.params)}"

    def exists(self, table, id):
        if not (row := self.db.execute(f"SELECT * FROM {table} WHERE id = ?", (id,)).fetchone()):
            raise ValueError(f"unknown id: {id}")
        return row

    def holds(self, e, plus=""):
        """A condition on tagging g. The + stops SQLite from starting at the tag."""
        op, attr = e["_op"], None
        if e.get("attr"):
            kind = self.exists("attr", e["attr"])[3]
            attr = f"g.attr_id = {self.param(e['attr'])}"
        if op == "HAS":
            return attr
        if op == "TAG":
            if e["tag"] not in self.tags:
                self.exists("tag", e["tag"])
                self.tags[e["tag"]] = json.dumps(self.app.expand(e["tag"]))
            return f"{attr + ' AND ' if attr else ''}{plus}g.tag_id IN (SELECT value FROM json_each({self.param(self.tags[e['tag']])}))"
        cmp, value = e["cmp"], e["value"]
        assert op == "ATTR" and cmp in ("=", "<", "<=", ">", ">=")
        if kind != "date":
            return f"{attr} AND g.value {cmp} {self.param(value)}"
        # A date is a period: 1970 runs from 1970 to 1970~, and all of its days sort between.
        bounds = {"=": (">=", "", "<", "~"), "<": ("<", ""), "<=": ("<", "~"), ">": (">=", "~"), ">=": (">=", "")}[cmp]
        return " AND ".join([attr] + [f"g.value {c} {self.param(value + end)}" for c, end in zip(bounds[::2], bounds[1::2])])

    def test(self, e, leaf):
        op = e["_op"]
        if op in ("AND", "OR"):
            return "(" + f" {op} ".join(self.test(x, leaf) for x in e["terms"]) + ")" if e["terms"] else str(int(op == "AND"))
        return f"NOT {self.test(e['term'], leaf)}" if op == "NOT" else leaf(e)

    def own(self, e):
        """Is it true of node x itself?"""
        def leaf(e):
            if e["_op"] == "NODE":
                self.exists({"cmp": "comp", "rec": "rec", "trk": "track", "rel": "release"}[e["id"][:3]], e["id"])
                return f"x.id = {self.param(e['id'])}"
            return f"EXISTS (SELECT 1 FROM tagging g WHERE g.node_id = x.id AND {self.holds(e, '+')})"
        return self.test(e, leaf)

    def inside(self, e):
        """Is node x in something this is true of?"""
        assert e["_op"] == "IN"
        key = json.dumps(e["term"])
        if key not in self.sets:
            self.sets[key] = f"in{len(self.sets)}", self.own(e["term"])
        return f"x.id IN {self.sets[key][0]}"

    def start(self, e, whole=None):
        """Where to start: (rough cost, [(condition, IN term it is from)], what is left to test)."""
        op = e["_op"]
        if op == "IN":
            s = self.start(e["term"], e["term"])
            return s and (s[0], s[1], None)
        if op == "NOT":
            return None
        if op in ("AND", "OR"):
            starts = [self.start(x, whole) for x in e["terms"]]
            if op == "OR":
                if None in starts:
                    return None
                return sum(s[0] for s in starts), [c for s in starts for c in s[1]], e if any(s[2] for s in starts) else None
            if not (some := [(s[0], n) for n, s in enumerate(starts) if s]):
                return None
            cost, best = min(some)
            left = [x for n, x in enumerate(e["terms"]) if n != best] + [starts[best][2]] * bool(starts[best][2])
            return cost, starts[best][1], {"_op": "AND", "terms": left} if left else None
        if op == "NODE":
            return 1, [(e, whole)], None
        if op != "TAG":
            return 50_000, [(e, whole)], None  # these scan
        params, self.params = self.params, []
        cond, used, self.params = self.holds(e), self.params, params
        n = self.db.execute(f"SELECT count(*) FROM (SELECT 1 FROM tagging g WHERE {cond} LIMIT 50000)", used).fetchone()[0]
        return n, [(e, whole)], None

    def negative(self, e):
        """Is there a NOT outside IN?"""
        return e["_op"] == "NOT" or any(map(self.negative, e.get("terms", [])))

    def sql(self):
        self.check(self.where)
        start = self.start(self.where)
        if start is None:
            raise ValueError("say what to find, not only what to leave out")
        _, conds, left = start
        seeds = []
        for cond, whole in conds:
            source = (f"SELECT {self.param(cond['id'])} AS id" if cond["_op"] == "NODE" else
                      f"SELECT g.node_id AS id FROM tagging g WHERE {self.holds(cond)} AND g.node_id NOT GLOB 'tag_*'")
            seeds.append(source if cond is whole else f"SELECT x.id FROM ({source}) x WHERE {self.own(whole)}")
        ctes = [f"seed(id) AS MATERIALIZED (SELECT DISTINCT id FROM ({' UNION ALL '.join(seeds) or 'SELECT NULL AS id WHERE 0'}))",
                walk("near", "SELECT id FROM seed")]
        found, near = "seed", "near"  # with nothing left to test, the seeds hold all the rest
        if left:
            # What is in something stays in it, so a term without NOT that is true of a node
            # is true of all inside it. Only the others need the walk back up.
            terms = left["terms"] if left["_op"] == "AND" else [left]
            tests = {no: [self.test(e, self.inside) for e in terms if self.negative(e) == no] for no in (False, True)}
            ctes.append(walk("around", "SELECT id FROM near", down=False))
            for name, own in self.sets.values():
                ctes.append(walk(name, f"SELECT x.id FROM around x WHERE {own}"))
            found = near = "fit"
            ctes.append(f"some(id) AS MATERIALIZED (SELECT x.id FROM near x WHERE {' AND '.join(tests[False]) or 1})")
            if tests[True]:  # a node is out if anything inside it is
                ctes.append(walk("out", f"SELECT x.id FROM some x WHERE NOT ({' AND '.join(tests[True])})", down=False))
            ctes.append(f"fit(id) AS MATERIALIZED (SELECT id FROM some{' WHERE id NOT IN out' if tests[True] else ''})")
        parents = " ".join(f"AND NOT (x.id GLOB '{k2}_*' AND EXISTS (SELECT 1 FROM {table} e WHERE e.{b} = x.id AND +e.{a} IN {near}))"
                           for table, k1, a, k2, b in LINKS)
        return "WITH RECURSIVE " + ",\n".join(ctes) + f"\nSELECT x.id FROM {found} x WHERE 1 {parents}", self.params

    def check(self, e, inside=False):
        """Refuse a misplaced op, or an id that isn't there."""
        op = e["_op"]
        if op not in (("AND", "OR", "NOT", "TAG", "ATTR", "HAS", "NODE") if inside else ("AND", "OR", "NOT", "IN")):
            raise ValueError(f"{op} {'inside' if inside else 'outside'} IN")
        for x in e.get("terms", []) + ([e["term"]] if "term" in e else []):
            self.check(x, inside or op == "IN")
        if op in ("TAG", "ATTR", "HAS", "NODE"):
            params, self.params = self.params, []
            self.own(e)
            self.params = params


class Check:
    """The same search, done the slow and obvious way."""

    def __init__(self, db):
        q = lambda s: db.execute(s).fetchall()
        self.comp = {r[0]: r[1:] for r in q("SELECT id, parent_id, name FROM comp")}
        self.rec, self.release = dict(q("SELECT id, name FROM rec")), dict(q("SELECT id, name FROM release"))
        self.track = {r[0]: r[1:] for r in q("SELECT id, rec_id, position FROM track ORDER BY rec_id, position")}
        self.files, self.plays, self.on, self.members = (defaultdict(list) for _ in range(4))
        for t, (r, _) in self.track.items():
            self.files[r].append(t)
        for t, c in q("SELECT track_id, comp_id FROM track_comp ORDER BY track_id, position"):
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
        self.nodes = [*self.comp, *self.track, *self.rec, *self.release]
        self.parents, self.contents = defaultdict(list), defaultdict(list)
        for links in (((p, c) for c, (p, _) in self.comp.items() if p), ((c, t) for t in self.plays for c in self.plays[t]),
                      ((r, t) for t, (r, _) in self.track.items()), ((x, r) for r in self.on for x in self.on[r])):
            for a, b in links:
                self.parents[b].append(a)
                self.contents[a].append(b)

    def above(self, c):
        return [c] + (self.above(self.comp[c][0]) if self.comp[c][0] else [])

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
                rows.append((ks, (self.comp[w][1] if w else "", w or "", self.rec[r], r, position), (None, w, r, t)))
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
        ("composer", "cmp", "tag", "person,group", 0),
        ("opus_no", "cmp", "text", None, 0), ("composed", "cmp", "date", None, 1),
        ("recorded", "rec", "date", None, 1), ("released", "rel", "date", None, 1), ("road trip", "rec,trk", "number", None, 1),
        ("conductor", "rec", "tag", "person,group", 0), ("soloist", "rec", "tag", "person,group", 0),
        ("artist", "rel", "tag", "person,group", 0)):
        attrs[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, kind, tag_kinds, single) VALUES (?, ?, ?, ?, ?, ?)",
                   (attrs[name], name, on, kind, tag_kinds, single))

    def date(first, last):  # as much of it as is known
        return f"{rnd.randint(first, last)}-{rnd.randint(1, 12):02}-{rnd.randint(1, 28):02}"[:rnd.choice((4, 4, 7, 10))]

    works = []
    classical = tracks * 3 // 4
    for w in range(classical * 15 // 100):
        work = new_id("cmp")
        db.execute("INSERT INTO comp(id, name) VALUES (?, ?)", (work, f"Work {w}"))
        tagging(work, "composer", often_first(who))
        tagging(work, None, rnd.choice(types))
        tagging(work, None, rnd.choice(keys))
        tagging(work, "composed", value=date(1600, 1990))
        tagging(work, "opus_no", value=str(w))
        parts = []
        for i in range(rnd.randint(2, 7)):
            parts.append(new_id("cmp"))
            db.execute("INSERT INTO comp(id, parent_id, position, name) VALUES (?, ?, ?, ?)", (parts[-1], work, i, f"Movement {i}"))
            tagging(parts[-1], None, rnd.choice(keys))
            if rnd.random() < 0.01:
                tagging(parts[-1], None, tags["christmas"])
        works.append((work, parts))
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
        work, parts = often_first(works)
        for i, comp in enumerate([work] if rnd.random() < 0.1 else parts):  # some are a single file
            t = new_id("trk")
            db.execute("INSERT INTO track(id, rec_id, position, path, mtime, blake3, title) VALUES (?, ?, ?, ?, ?, ?, ?)", (t, rec, i, f"{t}.m4a", 0, secrets.token_bytes(32), f"File {i}"))
            for at, c in enumerate(parts if comp == work else [comp]):
                db.execute("INSERT INTO track_comp VALUES (?, ?, ?)", (t, at, c))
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
        songs.append(new_id("cmp"))
        db.execute("INSERT INTO comp(id, name) VALUES (?, ?)", (songs[-1], f"Song {i}"))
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
            db.execute("INSERT INTO track_comp VALUES (?, 1, ?)", (t, song))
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
        "christmas, on a comp or a rec": in_(tag("christmas")),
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
    size = {x: db.execute(f"SELECT count(*) FROM {x}").fetchone()[0] for x in ("track", "comp", "rec", "release", "tag", "tagging")}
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
