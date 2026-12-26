"""Turns a JSON query into SQL, and what it finds into an ordered list of tracks. See README.

    python3 prototype/query.py LIBRARY QUERY        prints the tracks. QUERY is JSON, or the name of a playlist
"""
import json, sqlite3, sys

# What contains what: table, kind and id of the container, kind and id of the content.
LINKS = (("work", "wrk", "parent_id", "wrk", "id"), ("track_work", "wrk", "work_id", "trk", "track_id"),
         ("track", "rec", "rec_id", "trk", "id"), ("release_rec", "rel", "release_id", "rec", "rec_id"))
DEFAULT_SORT = ({"rel": "artist", "rec": "composer"}, {"rel": "released", "rec": "composed"})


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
        rec = columns(lambda a, d: f"coalesce({value('r.rec_id', 'rec', a['rec'], d)}, {value('w.id', 'wrk', a['rec'], d)})")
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
                CROSS JOIN work c ON c.id = (
                    SELECT tc.work_id FROM track t CROSS JOIN track_work tc ON tc.track_id = t.id
                    WHERE t.rec_id = r.rec_id ORDER BY t.position, tc.position LIMIT 1)
                UNION ALL SELECT f.rec_id, c.id, c.parent_id, c.name FROM first f CROSS JOIN work c ON c.id = f.parent_id),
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
                self.exists({"wrk": "work", "rec": "rec", "trk": "track", "rel": "release"}[e["id"][:3]], e["id"])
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


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: python3 prototype/query.py LIBRARY QUERY")
    db = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
    stored = db.execute("SELECT query FROM playlist WHERE name = ?", (sys.argv[2],)).fetchone()
    query = json.loads(stored[0] if stored else sys.argv[2])
    app = App(db)
    for _, work, rec, track in app.flatten(app.search(query), query.get("sort")):
        print(*db.execute("""SELECT (SELECT name FROM work WHERE id = ?), (SELECT name FROM rec WHERE id = ?), title, path
            FROM track WHERE id = ?""", (work, rec, track)).fetchone(), sep="\t")


if __name__ == "__main__":
    main()
