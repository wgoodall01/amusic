"""Turns a JSON query into SQL, and what it finds into an ordered list of tracks. See README.

    python3 prototype/query.py LIBRARY QUERY        prints the tracks. QUERY is JSON, or the name of a playlist
"""
import json, sqlite3, sys

# What contains what: table, kind and id of the container, kind and id of the content.
LINKS = (("work", "wrk", "parent_id", "wrk", "id"), ("rec_work", "wrk", "work_id", "rec", "rec_id"),
         ("rec", "rec", "parent_id", "rec", "id"))
# To sort by: an album goes by the first of these that it has, and any other track by the last.
DEFAULT_SORT = (("album_artist", "composer"), ("released", "composed"))


def walk(name, start, down=True, links=LINKS):
    """A CTE of the start nodes and all they contain, or all that contain them. One arm per
    link: SQLite can't inline a UNION view into a recursive query."""
    arms = "".join(
        f" UNION SELECT e.{to} FROM {name} d CROSS JOIN {table} e ON e.{at} = d.id WHERE d.id GLOB '{kind}_*' AND e.{to} IS NOT NULL"
        for table, k1, a, k2, b in links for kind, at, to in [(k1, a, b) if down else (k2, b, a)])
    return f"{name}(id) AS MATERIALIZED ({start}{arms})"


def ancestors(name, start):
    """A CTE of each start node with all that is above it in its own tree, itself included."""
    arms = "".join(f" UNION ALL SELECT u.id, p.parent_id, u.depth + 1 FROM {name} u CROSS JOIN {table} p ON p.id = u.node"
                   f" WHERE u.node GLOB '{kind}_*' AND p.parent_id IS NOT NULL" for table, kind in (("work", "wrk"), ("rec", "rec")))
    return f"{name}(id, node, depth) AS MATERIALIZED ({start}{arms})"


class App:
    """Keeps nothing between queries: the database is the only copy."""

    def __init__(self, db):
        self.db = db

    def expand(self, tag):
        """This tag and every tag that implies it."""
        return [r[0] for r in self.db.execute("""WITH RECURSIVE t(id) AS (SELECT ? UNION
            SELECT i.tag_id FROM t CROSS JOIN tag_implies i ON i.implies_id = t.id) SELECT id FROM t""", (tag,))]

    def search(self, query):
        """The biggest works and recs of which everything inside matches."""
        return [r[0] for r in self.db.execute(*Search(self, query).sql())]

    def flatten(self, nodes, sort=None):
        """What to play, in order: rows of (work, rec, track). An album has no work."""
        return self.db.execute(*self.flatten_sql(nodes, sort)).fetchall()

    def flatten_sql(self, nodes, sort):
        ids = dict(self.db.execute("SELECT name, id FROM attr"))
        keys = [((k["attr"],), k.get("desc")) for k in sort or ()] or [([ids[a] for a in names], False) for names in DEFAULT_SORT]
        params, ctes = [json.dumps(nodes)], []
        for n, (attrs, desc) in enumerate(keys):
            # The closest value counts: from the track up to the album, and then from the work up.
            arms = []
            for rank, attr in enumerate(attrs):
                params.append(attr)
                arms.append(f"""SELECT u.id, {rank * 10000} + u.depth AS far, coalesce(v.sort_name, v.name, g.value) AS v
                    FROM above u CROSS JOIN tagging g ON g.node_id = u.node AND g.attr_id = ?{len(params)}
                    LEFT JOIN tag v ON v.id = g.tag_id{" WHERE u.id IN (SELECT id FROM album)" if rank < len(attrs) - 1 else ""}""")
            pick = "max" if desc else "min"
            ctes.append(f"""key{n}(id, v, far) AS MATERIALIZED (SELECT id, v, min(far) FROM (
                SELECT id, far, {pick}(v) AS v FROM ({" UNION ALL ".join(arms)}) GROUP BY id, far) GROUP BY id)""")
        each = lambda f: "".join(f(n) for n in range(len(keys)))
        return f"""WITH RECURSIVE found(id) AS MATERIALIZED (SELECT value FROM json_each(?1)),
            album(id, name) AS MATERIALIZED (SELECT r.id, coalesce(r.name, '') FROM found CROSS JOIN rec r ON r.id = found.id
                WHERE r.asset_id IS NULL),
            on_album(album, id, asset_id, path) AS MATERIALIZED (SELECT id, id, NULL, '' FROM album UNION ALL
                SELECT d.album, r.id, r.asset_id, d.path || printf('%06d', r.position) FROM on_album d CROSS JOIN rec r ON r.parent_id = d.id),
            {walk("inside", "SELECT id FROM found WHERE id NOT IN (SELECT id FROM album)")},
            loose(id) AS MATERIALIZED (SELECT r.id FROM inside CROSS JOIN rec r ON r.id = inside.id
                WHERE r.asset_id IS NOT NULL AND r.id NOT IN (SELECT id FROM on_album)),
            place(id, node, name, path) AS (SELECT r.id, r.id, r.name, '' FROM loose CROSS JOIN rec r ON r.id = loose.id UNION ALL
                SELECT p.id, up.id, up.name, printf('%06d', r.position) || p.path
                FROM place p CROSS JOIN rec r ON r.id = p.node CROSS JOIN rec up ON up.id = r.parent_id),
            top(id, node, name, path) AS MATERIALIZED (SELECT p.* FROM place p CROSS JOIN rec r ON r.id = p.node WHERE r.parent_id IS NULL),
            first(id, work_id) AS MATERIALIZED (
                SELECT l.id, (SELECT work_id FROM rec_work WHERE rec_id = l.id ORDER BY position LIMIT 1) FROM loose l UNION ALL
                SELECT a.id, (SELECT w.work_id FROM on_album d CROSS JOIN rec_work w ON w.rec_id = d.id
                    WHERE d.album = a.id ORDER BY d.path, w.position LIMIT 1) FROM album a),
            {ancestors("above", "SELECT id, id, 0 FROM first UNION ALL SELECT id, work_id, 1000 FROM first WHERE work_id IS NOT NULL")},
            whole(id, work_id, name) AS MATERIALIZED (SELECT a.id, w.id, w.name FROM above a CROSS JOIN work w ON w.id = a.node
                WHERE w.parent_id IS NULL),
            {",".join(ctes)}
            SELECT work_id, rec_id, id FROM (
                SELECT NULL AS work_id, a.id AS rec_id, d.id, a.name AS n1, a.id AS n2, '' AS n3, '' AS n4, d.path{each(lambda n: f", k{n}.v AS k{n}")}
                FROM album a CROSS JOIN on_album d ON d.album = a.id{each(lambda n: f" LEFT JOIN key{n} k{n} ON k{n}.id = a.id")}
                WHERE d.asset_id IS NOT NULL
                UNION ALL SELECT w.work_id, coalesce(r.parent_id, r.id), t.id, coalesce(w.name, ''), coalesce(w.work_id, ''),
                    t.name, t.node, t.path{each(lambda n: f", k{n}.v")}
                FROM top t CROSS JOIN rec r ON r.id = t.id LEFT JOIN whole w ON w.id = t.id{each(lambda n: f" LEFT JOIN key{n} k{n} ON k{n}.id = t.id")})
            ORDER BY {"".join(f"k{n} {'DESC' if d else 'ASC'} NULLS LAST, " for n, (_, d) in enumerate(keys))}
                n1, n2, n3, n4, path, id""", params


class Search:
    """The SQL for one query.

    IN asks about one node above what is tested, or that itself. What can't be inherited is asked of
    that node. What can be is asked of the thing being tested, with all that comes down to it: so a
    track recorded in 1965, on an album from 1966, is only from 1965."""

    def __init__(self, app, query):
        assert query["v"] == 1
        self.app, self.db, self.where = app, app.db, query["where"]
        self.params, self.tags, self.sets, self.ctes = [], {}, {}, []
        self.attrs = {id: (kind, single, down) for id, kind, single, down in self.db.execute("SELECT id, kind, single, inheritable FROM attr")}
        # Attributes where a closer tag hides one from above. They matter to a tag that names no attribute.
        self.hiding = [id for id, (kind, single, down) in self.attrs.items() if kind == "tag" and single and down]

    def param(self, v):
        self.params.append(v)
        return f"?{len(self.params)}"

    def holds(self, e, plus=""):
        """A condition on tagging g. The + stops SQLite from starting at the tag."""
        op, attr = e["_op"], None
        if e.get("attr"):
            attr = f"g.attr_id = {self.param(e['attr'])}"
        if op == "HAS":
            return attr
        if op == "TAG":
            if e["tag"] not in self.tags:
                self.tags[e["tag"]] = json.dumps(self.app.expand(e["tag"]))
            return f"{attr + ' AND ' if attr else ''}{plus}g.tag_id IN (SELECT value FROM json_each({self.param(self.tags[e['tag']])}))"
        cmp, value = e["cmp"], e["value"]
        if self.attrs[e["attr"]][0] != "date":
            return f"{attr} AND g.value {cmp} {self.param(value)}"
        # A date is a period: 1970 runs from 1970 to 1970~, and all of its days sort between.
        bounds = {"=": (">=", "", "<", "~"), "<": ("<", ""), "<=": ("<", "~"), ">": (">=", "~"), ">=": (">=", "")}[cmp]
        return " AND ".join([attr] + [f"g.value {c} {self.param(value + end)}" for c, end in zip(bounds[::2], bounds[1::2])])

    def exact(self, e):
        """Is this true of all that's inside whatever is tagged so?"""
        if e["_op"] in ("NODE", "HAS"):
            return True
        if e.get("attr"):
            _, single, down = self.attrs[e["attr"]]
            return not (single and down)
        return not self.hiding

    def test(self, e, leaf):
        op = e["_op"]
        if op in ("AND", "OR"):
            return "(" + f" {op} ".join(self.test(x, leaf) for x in e["terms"]) + ")" if e["terms"] else str(int(op == "AND"))
        return f"NOT {self.test(e['term'], leaf)}" if op == "NOT" else leaf(e)

    def cte(self, prefix, key, make):
        """The name of a set of ids, made once for each key."""
        if (prefix, key) not in self.sets:
            sql = make()
            self.sets[prefix, key] = name = f"{prefix}{len(self.sets)}"
            self.ctes.append(f"{name}(id) AS MATERIALIZED ({sql})")
        return self.sets[prefix, key]

    def reaches(self, e):
        """What has this said of it, by itself or from above."""
        if e.get("attr") and self.attrs[e["attr"]][1] and e["_op"] != "HAS":  # only the closest counts
            return f"""SELECT g.id FROM (SELECT u.id, g.attr_id, g.tag_id, g.value, min(u.depth) FROM above u
                CROSS JOIN tagging g ON g.node_id = u.node AND g.attr_id = {self.param(e['attr'])} GROUP BY u.id) g WHERE {self.holds(e)}"""
        down = hidden = ""
        if not e.get("attr"):
            down = " AND coalesce((SELECT inheritable FROM attr WHERE id = g.attr_id), (SELECT inheritable FROM tag WHERE id = g.tag_id))"
            if self.hiding:
                hidden = f""" AND NOT EXISTS (SELECT 1 FROM above v CROSS JOIN tagging h ON h.node_id = v.node AND h.attr_id = g.attr_id
                    WHERE v.id = u.id AND v.depth < u.depth AND h.attr_id IN (SELECT value FROM json_each({self.param(json.dumps(self.hiding))})))"""
        return f"SELECT DISTINCT u.id FROM above u WHERE EXISTS (SELECT 1 FROM tagging g WHERE g.node_id = u.node AND {self.holds(e, '+')}{down}{hidden})"

    def about(self, e):
        """Is it true of u.node, for u.id?"""
        if e["_op"] == "NODE":
            return f"u.node = {self.param(e['id'])}"
        down = self.attrs[e["attr"]][2] if e.get("attr") else None
        reaches = lambda: "u.id IN " + self.cte("has", json.dumps(e), lambda: self.reaches(e))
        own = lambda: f"EXISTS (SELECT 1 FROM tagging g WHERE g.node_id = u.node AND {self.holds(e, '+')}"
        if down is not None:
            return reaches() if down else own() + ")"
        return f"""({own()} AND NOT coalesce((SELECT inheritable FROM attr WHERE id = g.attr_id),
            (SELECT inheritable FROM tag WHERE id = g.tag_id))) OR {reaches()})"""

    def inside(self, e):
        """Is x in something this is true of? A track is in its recs, and in the works it plays."""
        term = e["term"]
        if term["_op"] not in ("AND", "OR", "NOT", "NODE") and self.exact(term):  # then it doesn't matter who says it
            make = lambda: f"SELECT DISTINCT u.id FROM above u WHERE EXISTS (SELECT 1 FROM tagging g WHERE g.node_id = u.node AND {self.holds(term, '+')})"
        else:
            make = lambda: f"SELECT DISTINCT u.id FROM above u WHERE {self.test(term, self.about)}"
        name = self.cte("in", json.dumps(term), make)
        return f"(x.id IN {name} OR x.id GLOB 'rec_*' AND EXISTS (SELECT 1 FROM rec_work w WHERE w.rec_id = x.id AND +w.work_id IN {name}))"

    def start(self, e):
        """Where to start: (rough cost, conditions, what is left to test)."""
        op = e["_op"]
        if op == "IN":
            s = self.start(e["term"])
            return s and (s[0], s[1], e if s[2] else None)
        if op == "NOT":
            return None
        if op in ("AND", "OR"):
            starts = [self.start(x) for x in e["terms"]]
            if op == "OR":
                if None in starts:
                    return None
                return sum(s[0] for s in starts), [c for s in starts for c in s[1]], e if any(s[2] for s in starts) else None
            if not (some := [(s[0], n) for n, s in enumerate(starts) if s]):
                return None
            cost, best = min(some)
            left = [x for n, x in enumerate(e["terms"]) if n != best] + [starts[best][2]] * bool(starts[best][2])
            return cost, starts[best][1], {"_op": "AND", "terms": left} if left else None
        left = None if self.exact(e) else e
        if op == "NODE":
            return 1, [e], left
        if op != "TAG":
            return 50_000, [e], left  # these scan
        params, self.params = self.params, []
        cond, used, self.params = self.holds(e), self.params, params
        n = self.db.execute(f"SELECT count(*) FROM (SELECT 1 FROM tagging g WHERE {cond} LIMIT 50000)", used).fetchone()[0]
        return n, [e], left

    def sql(self):
        self.check(self.where)
        start = self.start(self.where)
        if start is None:
            raise ValueError("say what to find, not only what to leave out")
        _, conds, left = start
        seeds = [f"SELECT {self.param(c['id'])} AS id" if c["_op"] == "NODE" else
                 f"SELECT g.node_id AS id FROM tagging g WHERE {self.holds(c)} AND g.node_id NOT GLOB 'tag_*'" for c in conds]
        ctes = [walk("near", " UNION ".join(seeds) or "SELECT NULL WHERE 0")]
        match, fits = "near", "near"  # with nothing left to test, all of it matches
        works, recs = (LINKS[0], LINKS[1]), (LINKS[2],)
        if left:
            test = self.test(left, self.inside)
            ctes.append(ancestors("above", """SELECT id, id, 0 FROM (SELECT id FROM near UNION
                SELECT w.work_id FROM near CROSS JOIN rec_work w ON w.rec_id = near.id)"""))
            ctes += self.ctes
            ctes.append(f"match(id) AS MATERIALIZED (SELECT x.id FROM near x WHERE {test})")
            ctes.append(walk("out", "SELECT id FROM near WHERE id NOT IN match", down=False, links=works))
            ctes.append("fits(id) AS MATERIALIZED (SELECT id FROM match WHERE id GLOB 'wrk_*' AND id NOT IN out)")
            match = "match"
            fits = "fits"
        ctes += [
            # Tracks that aren't in a work we show. Recs are shown for these.
            f"""hit(id) AS MATERIALIZED (SELECT r.id FROM {match} m CROSS JOIN rec r ON r.id = m.id WHERE r.asset_id IS NOT NULL)""",
            f"""rest(id) AS MATERIALIZED (SELECT h.id FROM hit h WHERE NOT EXISTS (
                SELECT 1 FROM rec_work w WHERE w.rec_id = h.id AND +w.work_id IN {fits}))""",
            walk("shown", "SELECT id FROM rest", down=False, links=recs),
            walk("some", "SELECT id FROM hit WHERE EXISTS (SELECT 1 FROM rest)", down=False, links=recs),
            walk("part", """SELECT s.id FROM some s WHERE EXISTS (
                SELECT 1 FROM rec c WHERE c.parent_id = s.id AND +c.id NOT IN some)""", down=False, links=recs)]
        return "WITH RECURSIVE " + ",\n".join(ctes) + f"""
            SELECT x.id FROM {fits} x CROSS JOIN work w ON w.id = x.id WHERE w.parent_id IS NULL OR w.parent_id NOT IN {fits}
            UNION ALL SELECT x.id FROM shown x CROSS JOIN rec r ON r.id = x.id WHERE x.id NOT IN part
                AND (r.parent_id IS NULL OR r.parent_id IN part)""", self.params

    def check(self, e, inside=False):
        """Refuse a misplaced op, or an id that isn't there."""
        op = e["_op"]
        if op not in (("AND", "OR", "NOT", "TAG", "ATTR", "HAS", "NODE") if inside else ("AND", "OR", "NOT", "IN")):
            raise ValueError(f"{op} {'inside' if inside else 'outside'} IN")
        for x in e.get("terms", []) + ([e["term"]] if "term" in e else []):
            self.check(x, inside or op == "IN")
        if op == "ATTR":
            assert e["cmp"] in ("=", "<", "<=", ">", ">=")
        table = {"wrk": "work", "rec": "rec"}
        for id, kind in ((e.get("attr"), "attr"), (e.get("tag"), "tag"), (e.get("id"), table.get(e.get("id", "")[:3], "rec"))):
            if id and not self.db.execute(f"SELECT 1 FROM {kind} WHERE id = ?", (id,)).fetchone():
                raise ValueError(f"unknown id: {id}")


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: python3 prototype/query.py LIBRARY QUERY")
    db = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
    stored = db.execute("SELECT query FROM playlist WHERE name = ?", (sys.argv[2],)).fetchone()
    query = json.loads(stored[0] if stored else sys.argv[2])
    app = App(db)
    for work, rec, track in app.flatten(app.search(query), query.get("sort")):
        print(*db.execute("""SELECT (SELECT name FROM work WHERE id = ?), (SELECT name FROM rec WHERE id = ?), a.title, a.path
            FROM rec r JOIN asset a ON a.id = r.asset_id WHERE r.id = ?""", (work, rec, track)).fetchone(), sep="\t")


if __name__ == "__main__":
    main()
