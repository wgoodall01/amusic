"""Builds a large fake library, then times and checks queries on it.

    python3 bench.py [queries]        needs only the standard library

App.sql() is the reference for turning a query (see README) into SQL. Every result,
order included, is checked against Check, a slow evaluator in plain Python.
"""
import json, random, secrets, sqlite3, sys, time
from collections import Counter, defaultdict
from pathlib import Path

ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
DEFAULT_SORT = {"TRACKS": ("composer", "composed"), "RELEASES": ("artist", "released")}


def base62(n):
    out = ""
    for _ in range(8):
        n, r = divmod(n, 62)
        out = ALPHABET[r] + out
    return out


def new_id(kind):
    return f"{kind}_{base62(time.time_ns() // 10**6)}{base62(secrets.randbelow(62**8))}"


def flatten(e):
    """The terms of a top-level AND."""
    return [t for x in e["terms"] for t in flatten(x)] if e["_op"] == "AND" else [e]


class App:
    def __init__(self, db):
        """Hold the vocabulary in memory. Reload after any change to tags or taggings."""
        self.db = db
        self.attrs = {id: type for id, type in db.execute("SELECT id, type FROM attr")}
        self.tags = {id for id, in db.execute("SELECT id FROM tag")}
        self.ids = dict(db.execute("SELECT name, id FROM tag UNION ALL SELECT name, id FROM attr"))
        self.implied_by = defaultdict(list)
        for narrow, broad in db.execute(
            "SELECT node_id, tag_id FROM tagging WHERE attr_id IS NULL AND node_id GLOB 'tag_*'"):
            self.implied_by[broad].append(narrow)
        # How often each tag and attr is used, on which kinds of node.
        self.tag_uses, self.attr_uses = defaultdict(list), defaultdict(Counter)
        for attr, tag, kind, n in db.execute(
            "SELECT attr_id, tag_id, substr(node_id, 1, 3), count(*) FROM tagging GROUP BY tag_id, attr_id, 3"):
            self.tag_uses[tag].append((attr, kind, n))
            self.attr_uses[attr][kind] += n

    def expand(self, tag):
        """This tag and every tag that implies it."""
        seen, todo = {tag}, [tag]
        while todo:
            for t in self.implied_by[todo.pop()]:
                if t not in seen:
                    seen.add(t)
                    todo.append(t)
        return seen

    def validate(self, e, on_release):
        op = e["_op"]
        for x in e.get("terms", []):
            self.validate(x, on_release)
        if op in ("NOT", "ON"):
            self.validate(e["term"], on_release or op == "ON")
        if op == "ON" and on_release:
            raise ValueError("ON inside a release")
        if op == "TAG" and e["tag"] not in self.tags or e.get("attr") not in (None, *self.attrs):
            raise ValueError(f"unknown id: {e}")
        if op == "NODE":
            table = {"cmp": "comp", "rec": "rec", "trk": "track", "rel": "release"}[e["id"][:3]]
            if (table == "release") != on_release:
                raise ValueError("a release goes inside ON, and nothing else does")
            if not self.db.execute(f"SELECT 1 FROM {table} WHERE id = ?", (e["id"],)).fetchone():
                raise ValueError(f"unknown id: {e}")

    def uses(self, e):
        """How many nodes of each kind a condition is true of, roughly. No kind is left out."""
        if e["_op"] == "NODE":
            return Counter({e["id"][:3]: 1})
        if e["_op"] != "TAG":
            return self.attr_uses[e["attr"]]
        out = Counter()
        for tag in self.expand(e["tag"]):
            for attr, kind, n in self.tag_uses[tag]:
                if e.get("attr") in (None, attr):
                    out[kind] += n
        return out

    def kinds(self, e):
        """The kinds of node an expression depends on: cmp, rec, trk."""
        if e["_op"] == "ON":
            return {"rec"}
        terms = e.get("terms") or ([e["term"]] if "term" in e else None)
        if terms is None:
            return set() if "terms" in e else set(self.uses(e)) & {"cmp", "rec", "trk"}
        return set().union(*map(self.kinds, terms))

    def start(self, e):
        """Where a search could start: (cost, conditions, whether they say all that e does)."""
        op = e["_op"]
        if op == "NOT":
            return None
        if op == "ON":
            s = self.start(e["term"])
            return s and (s[0] * 10, [("ON", x) for x in s[1]], s[2])
        if op in ("AND", "OR"):
            all_ = [self.start(x) for x in e["terms"]]
            if op == "AND":
                cost, conds, exact = min(filter(None, all_), key=lambda s: s[0], default=(None, None, None))
                return conds and (cost, conds, exact and len(all_) == 1)
            return None if None in all_ else (sum(s[0] for s in all_), [x for s in all_ for x in s[1]], all(s[2] for s in all_))
        return sum(self.uses(e).values()) + (3000 if op in ("ATTR", "HAS") else 0), [e], True  # those scan

    def sql(self, query):
        assert query["v"] == 1
        releases = query["find"] == "RELEASES"
        self.validate(query["where"], releases)
        sort = query.get("sort") or [{"attr": self.ids[a]} for a in DEFAULT_SORT[query["find"]]]
        params, ctes = [], []

        def param(v):
            params.append(v)
            return f"?{len(params)}"

        def holds(e, plus):
            """A condition on tagging g. The + stops SQLite from starting at the tag."""
            attr = f"g.attr_id = {param(e['attr'])}" if e.get("attr") else None
            if e["_op"] == "HAS":
                return attr
            if e["_op"] == "TAG":
                tags = param(json.dumps(sorted(self.expand(e["tag"]))))
                return f"{attr + ' AND ' if attr else ''}{plus}g.tag_id IN (SELECT value FROM json_each({tags}))"
            cmp, value = e["cmp"], e["value"]
            assert cmp in ("=", "<", "<=", ">", ">=")
            if self.attrs[e["attr"]] != "date":
                return f"{attr} AND g.value {cmp} {param(value)}"
            # A date is a period: 1970 runs from 1970 to 1970~, and all of its days sort between.
            bounds = {"=": (">=", "", "<", "~"), "<": ("<", ""), "<=": ("<", "~"), ">": (">=", "~"), ">=": (">=", "")}[cmp]
            return " AND ".join([attr] + [f"g.value {c} {param(value + end)}" for c, end in zip(bounds[::2], bounds[1::2])])

        above = ("WITH RECURSIVE a(id) AS (SELECT b.id UNION ALL SELECT c.parent_id FROM a "
                 "CROSS JOIN comp c ON c.id = a.id WHERE c.parent_id IS NOT NULL) SELECT id FROM a")

        def test(e):
            """Is it true of track t and comp b? Inside ON, of release x?"""
            op = e["_op"]
            if op in ("AND", "OR"):
                return "(" + f" {op} ".join(map(test, e["terms"])) + ")" if e["terms"] else str(int(op == "AND"))
            if op == "NOT":
                return f"NOT {test(e['term'])}"
            if op == "ON":
                return ("EXISTS (SELECT 1 FROM release_rec rr CROSS JOIN release x ON x.id = rr.release_id "
                        f"WHERE rr.rec_id = t.rec_id AND {test_release(e['term'])})")
            used = self.uses(e)
            return test_nodes(e, [above] * ("cmp" in used) + ["t.rec_id, t.id"] * ("rec" in used or "trk" in used))

        def test_release(e):
            op = e["_op"]
            if op in ("AND", "OR"):
                return "(" + f" {op} ".join(map(test_release, e["terms"])) + ")" if e["terms"] else str(int(op == "AND"))
            return f"NOT {test_release(e['term'])}" if op == "NOT" else test_nodes(e, ["x.id"])

        def test_nodes(e, nodes):
            if e["_op"] == "NODE":  # EXISTS, because a track that plays nothing has a NULL comp
                id = param(e["id"])
                return f"EXISTS (SELECT 1 FROM ({above}) WHERE id = {id})" if nodes == [above] else f"{id} IN ({nodes[0]})"
            cond = holds(e, "+")
            return "(" + (" OR ".join(f"EXISTS (SELECT 1 FROM tagging g WHERE g.node_id IN ({n}) AND {cond})" for n in nodes) or "0") + ")"

        def seeds(conds):
            """The nodes that make the conditions true. A release stands for its recs."""
            out = []
            for c in conds:
                e = c[1] if isinstance(c, tuple) else c
                q = f"SELECT {param(e['id'])} AS id" if e["_op"] == "NODE" else f"SELECT g.node_id AS id FROM tagging g WHERE {holds(e, '')}"
                if isinstance(c, tuple):
                    q = f"SELECT rr.rec_id AS id FROM ({q}) s CROSS JOIN release_rec rr ON rr.release_id = s.id"
                out.append(q)
            return " UNION ".join(out) or "SELECT NULL AS id WHERE 0"

        def value(node, key):
            """What to sort by."""
            f = "max" if key.get("desc") else "min"
            return (f"(SELECT {f}(coalesce(t.sort_name, t.name, g.value)) FROM tagging g LEFT JOIN tag t ON t.id = g.tag_id "
                    f"WHERE g.node_id = {node} AND g.attr_id = {param(key['attr'])})")

        def order(keys, *rest):
            return ", ".join([f"{k} {'DESC' if s.get('desc') else 'ASC'} NULLS LAST" for k, s in zip(keys, sort)] + list(rest))

        terms = flatten(query["where"])
        starts = [(s[0], n, s) for n, e in enumerate(terms) if (s := self.start(e))]
        _, first, (_, conds, exact) = min(starts, key=lambda s: s[:2], default=(0, None, (0, None, False)))
        left = [e for n, e in enumerate(terms) if n != first or not exact]  # still to be tested
        both = lambda tests: " AND ".join(tests) or "1"

        if releases:
            source = "release x" if first is None else f"({seeds(conds)}) s CROSS JOIN release x ON x.id = s.id"
            keys = [f"r.k{n}" for n in range(len(sort))]
            columns = "".join(f", {value('x.id', k)} AS k{n}" for n, k in enumerate(sort))
            return f"""WITH r AS MATERIALIZED (SELECT x.id, x.name{columns} FROM {source}
                WHERE {both([test_release(e) for e in left])})
                SELECT t.id FROM r CROSS JOIN release_rec rr ON rr.release_id = r.id CROSS JOIN track t ON t.rec_id = rr.rec_id
                ORDER BY {order(keys, 'r.name', 'r.id', 'rr.position', 't.position')}""", params

        def down(name, start):  # comps, and all they contain
            ctes.append(f"{name}(id) AS ({start} UNION "
                        f"SELECT c.id FROM {name} x CROSS JOIN comp c ON c.parent_id = x.id)")

        def up(name, start):  # comps, and all that contain them: a file may play a whole work
            ctes.append(f"{name}(id) AS ({start} UNION SELECT c.parent_id FROM {name} x "
                        "CROSS JOIN comp c ON c.id = x.id WHERE c.parent_id IS NOT NULL)")

        # Some terms depend only on the comp, some only on the track. Test those apart.
        about = [self.kinds(e) for e in terms]
        comp_only = lambda e: self.kinds(e) == {"cmp"}
        music = [e for e in left if comp_only(e)]
        mixed = [e for e in left if "cmp" in self.kinds(e) and not comp_only(e)]
        tests = [test(e) for e in left if "cmp" not in self.kinds(e)]
        any_music = {"cmp"} in about
        source, base = "track t", "SELECT id FROM comp"
        if first is not None and about[first] == {"cmp"}:
            base = None
            down("base", f"SELECT id FROM ({seeds(conds)})")
        elif first is not None:
            ctes.append(f"start(id) AS MATERIALIZED ({seeds(conds)})")
            found = ("SELECT t.id FROM start CROSS JOIN track t ON t.rec_id = start.id "
                     "UNION SELECT t.id FROM start CROSS JOIN track t ON t.id = start.id")
            if "cmp" in about[first]:
                down("inside", "SELECT id FROM start")
                up("around", "SELECT id FROM inside")
                found += " UNION SELECT tc.track_id FROM around CROSS JOIN track_comp tc ON tc.comp_id = around.id"
            ctes.append(f"ok(id) AS MATERIALIZED (SELECT t.id FROM ({found}) s CROSS JOIN track t ON t.id = s.id WHERE {both(tests)})")
            tests, source = ["+t.id IN ok"], "ok CROSS JOIN track t ON t.id = ok.id"
            base = "SELECT tc.comp_id FROM ok CROSS JOIN track_comp tc ON tc.track_id = ok.id"
        if any_music:
            if base == "SELECT id FROM comp":
                ctes.append(f"base(id) AS ({base})")
            elif base:
                down("base", base)
            ctes.append(f"hit(id) AS MATERIALIZED (SELECT b.id FROM base b WHERE {both([test(e) for e in music])})")
            up("heard", "SELECT id FROM hit")
            # A track that plays nothing can still pass: it isn't by Mahler.
            silent = all(self.silent(e) for e, a in zip(terms, about) if a == {"cmp"})
            source = "(SELECT tc.track_id AS id FROM heard CROSS JOIN track_comp tc ON tc.comp_id = heard.id" + (
                " UNION ALL SELECT id FROM track WHERE id NOT IN (SELECT track_id FROM track_comp)" if silent else ""
                ) + ") s CROSS JOIN track t ON t.id = s.id"
        if mixed:
            hit = ("(b.id IN hit OR b.id IS NULL)" if silent else "b.id IN hit") if any_music else "1"
            tests.append(f"""EXISTS (SELECT 1 FROM (
                WITH RECURSIVE d(id) AS (SELECT comp_id FROM track_comp WHERE track_id = t.id
                                         UNION SELECT c.id FROM d CROSS JOIN comp c ON c.parent_id = d.id)
                SELECT id FROM d UNION ALL SELECT NULL WHERE NOT EXISTS (SELECT 1 FROM track_comp WHERE track_id = t.id)
                ) b WHERE {hit} AND {both([test(e) for e in mixed])})""")
        ctes.append(f"result AS MATERIALIZED (SELECT DISTINCT t.id, t.rec_id, t.position FROM {source} WHERE {both(tests)})")

        # Order: the first work each rec plays, then what to sort by.
        ctes.append("""first(rec_id, id, parent_id, name) AS (
            SELECT r.rec_id, c.id, c.parent_id, c.name FROM (SELECT DISTINCT rec_id FROM result) r
            CROSS JOIN comp c ON c.id = (
                SELECT tc.comp_id FROM track t CROSS JOIN track_comp tc ON tc.track_id = t.id
                WHERE t.rec_id = r.rec_id ORDER BY t.position, tc.position LIMIT 1)
            UNION ALL SELECT f.rec_id, c.id, c.parent_id, c.name FROM first f CROSS JOIN comp c ON c.id = f.parent_id)""")
        columns, keys = "", []
        for n, key in enumerate(sort):
            used = self.attr_uses[key["attr"]]
            columns += f", coalesce({value('r.rec_id', key) if used['rec'] else 'NULL'}, {value('w.id', key) if used['cmp'] else 'NULL'}) AS k{n}"
            keys.append(f"coalesce({value('result.id', key)}, f.k{n})" if used["trk"] else f"f.k{n}")
        ctes.append(f"""filed AS MATERIALIZED (
            SELECT r.rec_id, w.id, w.name{columns} FROM (SELECT DISTINCT rec_id FROM result) r
            LEFT JOIN first w ON w.rec_id = r.rec_id AND w.parent_id IS NULL)""")
        return "WITH RECURSIVE " + ",\n".join(ctes) + f"""
            SELECT result.id FROM result JOIN rec ON rec.id = result.rec_id JOIN filed f ON f.rec_id = result.rec_id
            ORDER BY {order(keys, 'f.name', 'f.id', 'rec.name', 'rec.id', 'result.position')}""", params

    def silent(self, e):
        """Is it true of a track that plays nothing, if it only depends on the comp?"""
        op = e["_op"]
        if op == "NOT":
            return not self.silent(e["term"])
        return {"AND": all, "OR": any}[op](map(self.silent, e["terms"])) if op in ("AND", "OR") else False

    def search(self, query):
        return [r[0] for r in self.db.execute(*self.sql(query))]


class Check:
    """The same search, done the slow and obvious way."""

    def __init__(self, db):
        q = lambda s: db.execute(s).fetchall()
        self.comp = {r[0]: r[1:] for r in q("SELECT id, parent_id, name FROM comp")}
        self.kids = defaultdict(list)
        for id, (parent, _) in self.comp.items():
            self.kids[parent].append(id)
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
        self.dates = {id for id, in q("SELECT id FROM attr WHERE type = 'date'")}
        self.taggings = defaultdict(list)
        for n, a, t, v in q("SELECT node_id, attr_id, tag_id, value FROM tagging"):
            self.taggings[n].append((a, t, v))
        self.implied, self.facts_ = {}, {}

    def above(self, c):
        return [c] + (self.above(self.comp[c][0]) if self.comp[c][0] else [])

    def below(self, c):
        return [c] + [x for k in self.kids[c] for x in self.below(k)]

    def implies(self, t):
        if t not in self.implied:
            self.implied[t] = {t}.union(*(self.implies(x) for a, x, _ in self.taggings[t] if a is None))
        return self.implied[t]

    def facts(self, node):
        if node not in self.facts_:
            self.facts_[node] = [(a, x, v) for a, t, v in self.taggings[node] for x in (self.implies(t) if t else [None])]
        return self.facts_[node]

    def compile(self, e):
        """A function from a comp (or None) and the other nodes to true or false."""
        op = e["_op"]
        if op in ("AND", "OR"):
            terms, f = [self.compile(x) for x in e["terms"]], all if op == "AND" else any
            return lambda c, nodes: f(x(c, nodes) for x in terms)
        if op in ("NOT", "ON"):
            term, memo = self.compile(e["term"]), {}
            if op == "NOT":
                return lambda c, nodes: not term(c, nodes)
            return lambda c, nodes: any(term(None, (x,)) for x in self.on[nodes[1]])
        compare = {"=": lambda v, w: v == w, "<": lambda v, w: v < w, ">": lambda v, w: v > w,
                   "<=": lambda v, w: v <= w, ">=": lambda v, w: v >= w}
        if e.get("attr") in self.dates:  # part of a date stands for all of it
            compare |= {"=": lambda v, w: v.startswith(w), ">": lambda v, w: v > w and not v.startswith(w),
                        "<=": lambda v, w: v <= w or v.startswith(w)}

        def true_of(node):
            if op == "NODE":
                return node == e["id"]
            if op == "TAG":
                return any(t == e["tag"] and e.get("attr") in (None, a) for a, t, _ in self.facts(node))
            return any(a == e["attr"] and (op == "HAS" or compare[e["cmp"]](v, e["value"])) for a, _, v in self.facts(node))

        memo = {None: False}

        def leaf(c, nodes):
            if c not in memo:
                memo[c] = any(map(true_of, self.above(c)))
            for n in nodes:
                if n not in memo:
                    memo[n] = true_of(n)
            return memo[c] or any(memo[n] for n in nodes)
        return leaf

    def value(self, node, key):
        """What to sort by."""
        found = [self.tag[t] if t else v for a, t, v in self.taggings.get(node, ()) if a == key["attr"]]
        return (max if key.get("desc") else min)(found) if found else None

    def search(self, query):
        where = self.compile(query["where"])
        sort = query.get("sort") or [{"attr": self.ids[a]} for a in DEFAULT_SORT[query["find"]]]
        if query["find"] == "RELEASES":
            found = sorted((x for x in self.release if where(None, (x,))), key=lambda x: (self.release[x], x))
            value = self.value
        else:
            found = [t for t, (r, _) in self.track.items()
                     if any(where(c, (t, r)) for p in self.plays[t] for c in self.below(p))
                     or not self.plays[t] and where(None, (t, r))]
            work = {}
            for r in {self.track[t][0] for t in found}:
                heard = [c for t in self.files[r] for c in self.plays[t]]
                work[r] = self.above(heard[0])[-1] if heard else None

            def tail(t):
                r, pos = self.track[t]
                return self.comp[work[r]][1] if work[r] else "", work[r] or "", self.rec[r], r, pos

            def value(t, key):
                r = self.track[t][0]
                return next((v for n in (t, r, work[r]) if (v := self.value(n, key)) is not None), None)
            found.sort(key=tail)
        for key in reversed(sort):
            v = {x: value(x, key) for x in found}
            found = (sorted((x for x in found if v[x] is not None), key=v.get, reverse=bool(key.get("desc")))
                     + [x for x in found if v[x] is None])
        if query["find"] == "RELEASES":
            return [t for x in found for r in self.members[x] for t in self.files[r]]
        return found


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
        db.execute("INSERT INTO tagging VALUES (?, ?, ?, ?)", (node, attrs[attr] if attr else None, tag, value))

    def tag(name, *implies, sort=None):
        tags[name] = id = new_id("tag")
        db.execute("INSERT INTO tag(id, name, sort_name) VALUES (?, ?, ?)", (id, name, sort))
        for t in implies:
            tagging(id, None, tags[t])
        return id

    for t in ("artist", "classical", "musical key", "minor", "major", "live", "studio", "mono", "popular", "album", "compilation", "christmas"):
        tag(t)
    for t in ("orchestral", "chamber", "vocal"):
        tag(t, "classical")
    tag("person", "artist")
    tag("group", "artist")
    keys = [tag(f"{k} {m}", m, "musical key") for k in "C C# D Eb E F F# G Ab A Bb B".split() for m in ("minor", "major")]
    forms = [tag(f"Form {i}", ("orchestral", "chamber", "vocal")[i % 3]) for i in range(60)]
    who = [tag(f"Composer {i}", "person", sort=f"{i * 7919 % composers:03}") for i in range(composers)]
    act = [tag(f"Artist {i}", "person" if i % 5 else "group") for i in range(artists)]
    attrs = {}
    for name, on, type, within, single in (
        ("composer", "cmp", "tag", "person", 0), ("key", "cmp", "tag", "musical key", 1),
        ("catalog", "cmp", "text", None, 0), ("composed", "cmp", "date", None, 1),
        ("recorded", "rec", "date", None, 1), ("released", "rel", "date", None, 1), ("road trip", "rec,trk", "number", None, 1),
        ("conductor", "rec", "tag", "person", 0), ("performer", "rec", "tag", "artist", 0),
        ("artist", "rel", "tag", "artist", 0)):
        attrs[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, type, within_tag, single) VALUES (?, ?, ?, ?, ?, ?)",
                   (attrs[name], name, on, type, tags.get(within), single))

    def date(first, last):  # as much of it as is known
        return f"{rnd.randint(first, last)}-{rnd.randint(1, 12):02}-{rnd.randint(1, 28):02}"[:rnd.choice((4, 4, 7, 10))]

    works = []
    classical = tracks * 3 // 4
    for w in range(classical * 15 // 100):
        work = new_id("cmp")
        db.execute("INSERT INTO comp(id, name) VALUES (?, ?)", (work, f"Work {w}"))
        tagging(work, "composer", often_first(who))
        tagging(work, None, rnd.choice(forms))
        tagging(work, "key", rnd.choice(keys))
        tagging(work, "composed", value=date(1600, 1990))
        tagging(work, "catalog", value=f"Op. {w}")
        parts = []
        for i in range(rnd.randint(2, 7)):
            parts.append(new_id("cmp"))
            db.execute("INSERT INTO comp(id, parent_id, position, name) VALUES (?, ?, ?, ?)", (parts[-1], work, i, f"Movement {i}"))
            tagging(parts[-1], "key", rnd.choice(keys))
            if rnd.random() < 0.01:
                tagging(parts[-1], None, tags["christmas"])
        works.append((work, parts))
    people = [a for i, a in enumerate(act) if i % 5]
    n = 0
    while n < classical:
        rec = new_id("rec")
        db.execute("INSERT INTO rec(id, name) VALUES (?, ?)", (rec, f"Recording {n}"))
        tagging(rec, "conductor", often_first(people))
        for a in {often_first(act) for _ in range(3)}:
            tagging(rec, "performer", a)
        tagging(rec, None, tags[rnd.choice(("live", "studio", "studio"))])
        tagging(rec, "recorded", value=date(1930, 2020))
        work, parts = often_first(works)
        for i, comp in enumerate([work] if rnd.random() < 0.1 else parts):  # some are a single file
            t = new_id("trk")
            db.execute("INSERT INTO track(id, rec_id, position, path, title) VALUES (?, ?, ?, ?, ?)", (t, rec, i, f"/{t}", f"File {i}"))
            db.execute("INSERT INTO track_comp VALUES (?, 1, ?)", (t, comp))
            n += 1
        if rnd.random() < 0.02:
            t = new_id("trk")  # applause: plays nothing
            db.execute("INSERT INTO track(id, rec_id, position, path, title) VALUES (?, ?, 99, ?, 'Applause')", (t, rec, f"/{t}"))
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
            tagging(recs[-1], "performer", artist)
            tagging(recs[-1], None, tags[rnd.choice(("live", "studio", "studio"))])
            tagging(recs[-1], "recorded", value=date(year, year))
            t = new_id("trk")
            db.execute("INSERT INTO track(id, rec_id, position, path, title) VALUES (?, ?, 0, ?, ?)", (t, recs[-1], f"/{t}", f"File {n}"))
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
    """Things that are true of some track, combined at random."""
    t = rnd.choice(tracks)
    r = check.track[t][0]
    comps = check.above(check.plays[t][0]) if check.plays[t] else []

    def cond(nodes):
        """A condition that is true of one of these nodes."""
        facts = [f for n in nodes for f in check.facts(n)]
        if not facts or rnd.random() < 0.05:
            return {"_op": "NODE", "id": rnd.choice(nodes)}
        attr, tag, value = rnd.choice(facts)
        if attr and rnd.random() < 0.05:
            return {"_op": "HAS", "attr": attr}
        if tag:
            return {"_op": "TAG", "tag": tag} | ({"attr": attr} if attr and rnd.random() < 0.8 else {})
        if attr in check.dates:
            value = value[:rnd.choice((4, 7, 10))]
        return {"_op": "ATTR", "attr": attr, "cmp": rnd.choice(("=", "<=", ">=", ">", "<")), "value": value}

    def expr(nodes, depth):
        x = rnd.random()
        if depth and x < 0.35:
            return {"_op": rnd.choice(("AND", "OR")), "terms": [expr(nodes, depth - 1) for _ in range(rnd.randint(1, 3))]}
        if depth and x < 0.45:
            return {"_op": "NOT", "term": expr(nodes, depth - 1)}
        if depth and x < 0.6 and nodes[0] == t and check.on[r]:
            return {"_op": "ON", "term": expr([rnd.choice(check.on[r])], depth - 1)}
        return cond(nodes)

    releases = check.on[r] and rnd.random() < 0.15
    nodes = [rnd.choice(check.on[r])] if releases else [t, r, *comps]
    query = {"v": 1, "find": "RELEASES" if releases else "TRACKS",
             "where": {"_op": "AND", "terms": [expr(nodes, 2) for _ in range(rnd.randint(1, 5))]}}
    if rnd.random() < 0.4:
        attrs = ("artist", "released") if releases else ("performer", "recorded", "composed", "key", "road trip")
        query["sort"] = [{"attr": check.ids[a], "desc": rnd.random() < 0.5} for a in rnd.sample(attrs, rnd.randint(1, 2))]
    return query


def examples(id):
    tag = lambda tag, attr=None: {"_op": "TAG", "tag": id[tag]} | ({"attr": id[attr]} if attr else {})
    attr = lambda attr, cmp, value: {"_op": "ATTR", "attr": id[attr], "cmp": cmp, "value": value}
    no = lambda e: {"_op": "NOT", "term": e}
    both = lambda *terms: {"_op": "AND", "terms": list(terms)}
    either = lambda *terms: {"_op": "OR", "terms": list(terms)}
    on = lambda *terms: {"_op": "ON", "term": both(*terms)}
    tracks = {
        "one composer": tag("Composer 20", "composer"),
        "composer, minor, recorded after 1960, not live": both(
            tag("Composer 5", "composer"), tag("minor", "key"), attr("recorded", ">", "1960"), no(tag("live"))),
        "artist, classical, studio": both(tag("Artist 40", "performer"), tag("classical"), tag("studio")),
        "composer 5 or 6, or conducted by artist 41": either(
            tag("Composer 5", "composer"), tag("Composer 6", "composer"), tag("Artist 41", "conductor")),
        "live, on a compilation released after 1990": both(tag("live"), on(tag("compilation"), attr("released", ">", "1990"))),
        "popular, not on any release": both(tag("popular"), no(on())),
        "christmas, on a comp or a rec": tag("christmas"),
        "ten broad conditions": both(
            tag("classical"), tag("orchestral"), tag("minor", "key"), tag("person", "composer"), attr("composed", ">", "1700"),
            attr("composed", "<", "1950"), tag("person", "conductor"), tag("studio"), attr("recorded", ">", "1950"), no(tag("mono"))),
        "everything classical": tag("classical"),
    }
    out = {name: {"v": 1, "find": "TRACKS", "where": e} for name, e in tracks.items()}
    out["road trip, in its own order"] = {"v": 1, "find": "TRACKS", "where": {"_op": "HAS", "attr": id["road trip"]}, "sort": [{"attr": id["road trip"]}]}
    out["one artist's albums"] = {"v": 1, "find": "RELEASES", "where": both(tag("Artist 3", "artist"), tag("album"))}
    return out


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 40
    clock = time.perf_counter
    t = clock()
    db = build()
    taken = clock() - t
    size = {x: db.execute(f"SELECT count(*) FROM {x}").fetchone()[0] for x in ("track", "comp", "rec", "release", "tag", "tagging")}
    print("built", ", ".join(f"{n:,} {x}s" for x, n in size.items()), f"in {taken:.0f}s")
    t = clock()
    app = App(db)
    print(f"vocabulary loaded in {(clock() - t) * 1000:.0f} ms")
    check, rnd = Check(db), random.Random(7)
    tracks = [r[0] for r in db.execute("SELECT id FROM track ORDER BY rowid")]

    def timed(query):
        t = clock()
        found = app.search(query)
        ms = (clock() - t) * 1000
        assert found == check.search(query), f"wrong result: {json.dumps(query)}"
        return ms, len(found)

    for name, query in examples(app.ids).items():
        ms, n = timed(query)
        print(f"{ms:6.0f} ms {n:7,} tracks  {name}")
    runs = sorted(timed(random_query(check, rnd, tracks)) for _ in range(count))
    at = lambda q: f"{runs[min(int(count * q), count - 1)][0]:.0f}"
    print(f"{count} random queries, all correct: median {at(.5)} ms, 95th percentile {at(.95)} ms, slowest {at(1)} ms")


if __name__ == "__main__":
    main()
