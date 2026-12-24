"""Builds a large fake library, then times and checks searches written as generated SQL.

    python3 bench.py [searches]        needs only the standard library

App.sql() is the reference for how search works. Every result, order included, is
checked against check(), a slow evaluator in plain Python.
"""
import json, random, secrets, sqlite3, sys, time
from collections import defaultdict
from pathlib import Path

ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"


def base62(n):
    out = ""
    for _ in range(8):
        n, r = divmod(n, 62)
        out = ALPHABET[r] + out
    return out


def new_id(kind):
    return f"{kind}_{base62(time.time_ns() // 10**6)}{base62(secrets.randbelow(62**8))}"


# A condition is (side, attr, op, value, negate).
#   side  "comp", "rec" or "release"; or "word", which looks for value in every tag and name
#   attr  an attribute's name, or None for a plain tag
#   op    "=" with a tag's name, or a comparison with a number
class App:
    def __init__(self, db):
        """Hold the tag vocabulary in memory. Reload it when tags change."""
        self.db = db
        self.tags = {name: id for id, name in db.execute("SELECT id, name FROM tag")}
        self.attrs = {name: id for id, name in db.execute("SELECT id, name FROM attr")}
        self.implied_by = defaultdict(list)
        for narrow, broad in db.execute(
            "SELECT node_id, tag_id FROM tagging WHERE attr_id IS NULL AND node_id GLOB 'tag_*'"):
            self.implied_by[broad].append(narrow)
        # How often each tag is used. Only guides the choice of starting point.
        self.uses = {(a, t): n for a, t, n in db.execute(
            "SELECT attr_id, tag_id, count(*) FROM tagging WHERE tag_id IS NOT NULL GROUP BY tag_id, attr_id")}

    def expand(self, ids):
        """These tags and every tag that implies them."""
        seen = set(ids)
        todo = list(seen)
        while todo:
            for t in self.implied_by[todo.pop()]:
                if t not in seen:
                    seen.add(t)
                    todo.append(t)
        return seen

    def sql(self, conds):
        """Start from the rarest tag, walk to comps or tracks, and test the rest on those."""
        params, ctes = [], []

        def param(v):
            params.append(v)
            return f"?{len(params)}"

        def ids_in(ids):
            return f"(SELECT value FROM json_each({param(json.dumps(sorted(ids)))}))"

        def compile(cond):
            side, attr, op, value, negate = cond
            attr_id = self.attrs[attr] if attr else None
            tags = self.expand([self.tags[value]]) if isinstance(value, str) else None
            uses = sum(self.uses.get((attr_id, t), 0) for t in tags) if tags else 10**9
            return dict(side=side, attr=attr_id, op=op, value=value, negate=negate, tags=tags, uses=uses)

        def where(c, plus=""):  # the + stops SQLite from starting at the tag instead of the node
            a = "g.attr_id IS NULL" if c["attr"] is None else f"g.attr_id = {param(c['attr'])}"
            if c["tags"]:
                return f"{a} AND {plus}g.tag_id IN {ids_in(c['tags'])}"
            assert c["op"] in ("=", "<", ">", "<=", ">=")
            return f"{a} AND {plus}g.value {c['op']} {param(c['value'])}"

        def test(c, nodes):
            return (f"{'NOT ' if c['negate'] else ''}EXISTS (SELECT 1 FROM tagging g "
                    f"WHERE g.node_id IN ({nodes}) AND {where(c, '+')})")

        def down(name, start):  # comps, and all they contain
            ctes.append(f"{name}(id) AS ({start} UNION "
                        f"SELECT c.id FROM {name} x CROSS JOIN comp c ON c.parent_id = x.id)")

        def up(name, start):  # comps, and all that contain them: a file may play a whole work
            ctes.append(f"{name}(id) AS ({start} UNION SELECT c.parent_id FROM {name} x "
                        "CROSS JOIN comp c ON c.id = x.id WHERE c.parent_id IS NOT NULL)")

        ancestors = ("WITH RECURSIVE a(id) AS (SELECT b.id UNION ALL SELECT c.parent_id FROM a "
                     "CROSS JOIN comp c ON c.id = a.id WHERE c.parent_id IS NOT NULL) SELECT id FROM a")

        tests, words = [], []  # tests on track t
        for n, (_, _, _, word, negate) in enumerate(c for c in conds if c[0] == "word"):
            tags = ids_in(self.expand(id for name, id in self.tags.items() if word.lower() in name.lower()))
            like = param(f"%{word}%")
            down(f"wd{n}", f"SELECT node_id FROM tagging WHERE tag_id IN {tags} AND node_id GLOB 'cmp_*' "
                           f"UNION SELECT id FROM comp WHERE name LIKE {like}")
            up(f"wu{n}", f"SELECT id FROM wd{n}")
            ctes.append(f"""w{n}(id) AS (
                SELECT tc.track_id FROM wu{n} CROSS JOIN track_comp tc ON tc.comp_id = wu{n}.id
                UNION SELECT id FROM track WHERE title LIKE {like}
                UNION SELECT node_id FROM tagging WHERE tag_id IN {tags} AND node_id GLOB 'trk_*'
                UNION SELECT t.id FROM (SELECT node_id AS id FROM tagging WHERE tag_id IN {tags} AND node_id GLOB 'rec_*'
                                        UNION SELECT id FROM rec WHERE name LIKE {like}
                                        UNION SELECT rr.rec_id FROM (
                                            SELECT node_id AS id FROM tagging WHERE tag_id IN {tags} AND node_id GLOB 'rel_*'
                                            UNION SELECT id FROM release WHERE name LIKE {like}) x
                                        CROSS JOIN release_rec rr ON rr.release_id = x.id) r
                      CROSS JOIN track t ON t.rec_id = r.id)""")
            tests.append(f"+t.id {'NOT ' if negate else ''}IN w{n}")
            if not negate:
                words.append(f"w{n}")

        cs = sorted((compile(c) for c in conds if c[0] != "word"), key=lambda c: (c["negate"], c["uses"]))
        start = cs[0] if cs and not cs[0]["negate"] else None
        comp_conds = [c for c in cs if c["side"] == "comp"]
        tests += [test(c, "t.id, t.rec_id") for c in cs if c["side"] == "rec" and c is not start]
        rel_conds = [c for c in cs if c["side"] == "release"]
        if rel_conds:  # recs on a release that meets all of them
            c = rel_conds[0]
            by_tag = c["tags"] and not c["negate"]
            base = f"(SELECT g.node_id AS id FROM tagging g WHERE {where(c)})" if by_tag else "release"
            rest = [test(c, "x.id") for c in rel_conds[1 if by_tag else 0:]]
            ctes.append(f"""released(id) AS MATERIALIZED (
                SELECT DISTINCT rr.rec_id FROM {base} x CROSS JOIN release_rec rr ON rr.release_id = x.id
                WHERE {' AND '.join(rest) or '1'})""")
            if start is not c:
                tests.append("+t.rec_id IN released")
        source = f"{words[0]} CROSS JOIN track t ON t.id = {words[0]}.id" if words else "track t"
        if start and start["side"] != "comp":
            ctes.append(f"start(id) AS ({'SELECT id FROM released' if start['side'] == 'release' else f'SELECT g.node_id FROM tagging g WHERE {where(start)}'})")
            ctes.append(f"""ok(id) AS MATERIALIZED (
                SELECT t.id FROM (SELECT t.id FROM start CROSS JOIN track t ON t.rec_id = start.id
                                  UNION SELECT t.id FROM start CROSS JOIN track t ON t.id = start.id) s
                CROSS JOIN track t ON t.id = s.id WHERE {' AND '.join(tests) or '1'})""")
            tests, source = ["+t.id IN ok"], "ok CROSS JOIN track t ON t.id = ok.id"
        if comp_conds:
            if start and start["side"] == "comp":
                down("base", f"SELECT g.node_id FROM tagging g WHERE {where(start)}")
            elif start:
                down("base", "SELECT tc.comp_id FROM ok CROSS JOIN track_comp tc ON tc.track_id = ok.id")
            else:
                ctes.append("base(id) AS (SELECT id FROM comp)")
            rest = [test(c, ancestors) for c in comp_conds if c is not start]
            ctes.append(f"hit(id) AS (SELECT b.id FROM base b WHERE {' AND '.join(rest) or '1'})")
            up("heard", "SELECT id FROM hit")
            source = ("heard CROSS JOIN track_comp tc ON tc.comp_id = heard.id "
                      "CROSS JOIN track t ON t.id = tc.track_id")
        ctes.append(f"""result AS MATERIALIZED (
            SELECT DISTINCT t.id, t.rec_id, t.position FROM {source} WHERE {' AND '.join(tests) or '1'})""")

        # Listening order: file each rec under its earliest release with an artist, or
        # else under the first work it plays.
        composer, artist, year = (param(self.attrs[a]) for a in ("composer", "artist", "year"))
        who = lambda node, attr: (f"(SELECT min(coalesce(t.sort_name, t.name)) FROM tagging g CROSS JOIN tag t ON t.id = g.tag_id "
                                  f"WHERE g.node_id = {node} AND g.attr_id = {attr})")
        when = lambda node: f"(SELECT min(value) FROM tagging WHERE node_id = {node} AND attr_id = {year})"
        ctes.append(f"""home AS MATERIALIZED (
            SELECT rr.rec_id, rr.release_id AS id, rr.position FROM (SELECT DISTINCT rec_id FROM result) r
            CROSS JOIN release_rec rr ON rr.rec_id = r.rec_id AND rr.release_id = (
                SELECT x.release_id FROM release_rec x WHERE x.rec_id = r.rec_id
                AND EXISTS (SELECT 1 FROM tagging g WHERE g.node_id = x.release_id AND g.attr_id = {artist})
                ORDER BY {when('x.release_id')} NULLS LAST, x.release_id LIMIT 1))""")
        ctes.append("""first(rec_id, id, parent_id, name) AS (
            SELECT r.rec_id, c.id, c.parent_id, c.name FROM (SELECT rec_id FROM result EXCEPT SELECT rec_id FROM home) r
            CROSS JOIN comp c ON c.id = (
                SELECT tc.comp_id FROM track t CROSS JOIN track_comp tc ON tc.track_id = t.id
                WHERE t.rec_id = r.rec_id ORDER BY t.position, tc.position LIMIT 1)
            UNION ALL SELECT f.rec_id, c.id, c.parent_id, c.name FROM first f CROSS JOIN comp c ON c.id = f.parent_id)""")
        ctes.append(f"""filed AS MATERIALIZED (
            SELECT rec_id, {who('first.id', composer)} AS who, {when('first.id')} AS year, name, id, NULL AS position
            FROM first WHERE parent_id IS NULL
            UNION ALL
            SELECT home.rec_id, {who('home.id', artist)}, {when('home.id')}, release.name, home.id, home.position
            FROM home CROSS JOIN release ON release.id = home.id)""")
        return "WITH RECURSIVE " + ",\n".join(ctes) + """
            SELECT result.id FROM result JOIN rec ON rec.id = result.rec_id
            LEFT JOIN filed f ON f.rec_id = result.rec_id
            ORDER BY f.who NULLS LAST, f.year NULLS LAST, f.name, f.id, f.position, rec.name, rec.id, result.position""", params

    def search(self, conds):
        return [r[0] for r in self.db.execute(*self.sql(conds))]


class Check:
    """The same search, done the slow and obvious way."""

    def __init__(self, db):
        q = lambda s: db.execute(s).fetchall()
        self.comp = {r[0]: r[1:] for r in q("SELECT id, parent_id, name FROM comp")}
        self.kids = defaultdict(list)
        for id, (parent, _) in self.comp.items():
            self.kids[parent].append(id)
        self.rec = dict(q("SELECT id, name FROM rec"))
        self.track = {r[0]: r[1:] for r in q("SELECT id, rec_id, position, title FROM track")}
        self.plays = defaultdict(list)
        for t, c in q("SELECT track_id, comp_id FROM track_comp ORDER BY track_id, position"):
            self.plays[t].append(c)
        self.tag = {r[0]: r[1:] for r in q("SELECT id, name, sort_name FROM tag")}
        attr = dict(q("SELECT id, name FROM attr"))
        self.taggings = defaultdict(list)
        for n, a, t, v in q("SELECT node_id, attr_id, tag_id, value FROM tagging"):
            self.taggings[n].append((attr.get(a), t, v))
        self.release = dict(q("SELECT id, name FROM release"))
        self.on = defaultdict(list)
        for x, pos, r in q("SELECT release_id, position, rec_id FROM release_rec"):
            self.on[r].append((x, pos))
        self.implied, self.own = {}, {}
        opening = {}
        for t, (r, pos, _) in self.track.items():
            if self.plays[t] and (r not in opening or pos < opening[r][0]):
                opening[r] = (pos, self.plays[t][0])
        last = (1, 0)
        who = lambda n, attr: min(((0, self.tag[t][1] or self.tag[t][0]) for a, t, _ in self.taggings[n] if a == attr), default=last)
        when = lambda n: min(((0, v) for a, _, v in self.taggings[n] if a == "year"), default=last)
        self.order = {}
        for r, name in self.rec.items():
            key = (last, last, "", "", 0)
            albums = [(when(x), x, pos) for x, pos in self.on[r] if who(x, "artist") != last]
            if albums:
                year, x, pos = min(albums)
                key = (who(x, "artist"), year, self.release[x], x, pos)
            elif r in opening:
                w = self.above(opening[r][1])[-1]
                key = (who(w, "composer"), when(w), self.comp[w][1], w, 0)
            self.order[r] = key + (name, r)

    def above(self, c):
        out = []
        while c:
            out.append(c)
            c = self.comp[c][0]
        return out

    def below(self, c):
        return [c] + [x for k in self.kids[c] for x in self.below(k)]

    def implies(self, t):
        if t not in self.implied:
            self.implied[t] = {t}.union(*(self.implies(x) for a, x, _ in self.taggings[t] if a is None))
        return self.implied[t]

    def facts(self, node):
        if node not in self.own:
            self.own[node] = [(a, self.tag[x][0]) for a, t, _ in self.taggings[node] if t for x in self.implies(t)]
            self.own[node] += [(a, v) for a, t, v in self.taggings[node] if not t]
        return self.own[node]

    def search(self, conds):
        ops = {"=": lambda a, b: a == b, ">": lambda a, b: a > b, "<": lambda a, b: a < b}

        def holds(cond, nodes, names):
            side, attr, op, value, negate = cond
            if side == "word":
                w = value.lower()
                return any(w in n.lower() for n in names) or any(
                    isinstance(v, str) and w in v.lower() for n in nodes for _, v in self.facts(n))
            return negate != any(a == attr and isinstance(v, str) == isinstance(value, str) and ops[op](v, value)
                                 for n in nodes for a, v in self.facts(n))

        by_side = lambda s: [c for c in conds if c[0] == s]
        comp_ok, word_comp, rec_ok, rel_ok, out = {}, {}, {}, {}, []
        for t, (r, pos, title) in self.track.items():
            if by_side("rec"):
                if self.taggings.get(t) or r not in rec_ok:
                    rec_ok[r] = all(holds(c, (t, r), ()) for c in by_side("rec"))
                if not rec_ok[r]:
                    continue
            if by_side("release"):
                if r not in rel_ok:
                    rel_ok[r] = any(all(holds(c, (x,), ()) for c in by_side("release")) for x, _ in self.on[r])
                if not rel_ok[r]:
                    continue
            if by_side("comp"):
                for p in self.plays[t]:
                    if p not in comp_ok:
                        comp_ok[p] = any(all(holds(c, self.above(b), ()) for c in by_side("comp")) for b in self.below(p))
                if not any(comp_ok[p] for p in self.plays[t]):
                    continue
            ok = True
            for c in by_side("word"):
                albums = [x for x, _ in self.on[r]]
                found = holds(c, (t, r, *albums), (title, self.rec[r], *(self.release[x] for x in albums)))
                for p in self.plays[t]:
                    if (c, p) not in word_comp:
                        nodes = set(self.above(p) + self.below(p))
                        word_comp[c, p] = holds(c, nodes, [self.comp[n][1] for n in nodes])
                    found = found or word_comp[c, p]
                ok = ok and found != bool(c[4])
            if ok:
                out.append((self.order[r], pos, t))
        return [t for _, _, t in sorted(out)]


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

    for t in ("artist", "classical", "musical key", "minor", "major", "live", "studio", "mono", "popular", "album", "compilation"):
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
        ("catalog", "cmp", "text", None, 0), ("year", "cmp,rec,rel", "number", None, 1),
        ("conductor", "rec", "tag", "person", 0), ("performer", "rec", "tag", "artist", 0),
        ("artist", "rel", "tag", "artist", 0)):
        attrs[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, type, within_tag, single) VALUES (?, ?, ?, ?, ?, ?)",
                   (attrs[name], name, on, type, tags.get(within), single))
    works = []
    classical = tracks * 3 // 4
    for w in range(classical * 15 // 100):
        work = new_id("cmp")
        db.execute("INSERT INTO comp(id, name) VALUES (?, ?)", (work, f"Work {w}"))
        tagging(work, "composer", often_first(who))
        tagging(work, None, rnd.choice(forms))
        tagging(work, "key", rnd.choice(keys))
        tagging(work, "year", value=rnd.randint(1600, 1990))
        tagging(work, "catalog", value=f"Op. {w}")
        parts = []
        for i in range(rnd.randint(2, 7)):
            parts.append(new_id("cmp"))
            db.execute("INSERT INTO comp(id, parent_id, position, name) VALUES (?, ?, ?, ?)", (parts[-1], work, i, f"Movement {i}"))
            tagging(parts[-1], "key", rnd.choice(keys))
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
        tagging(rec, "year", value=rnd.randint(1930, 2020))
        work, parts = often_first(works)
        for i, comp in enumerate([work] if rnd.random() < 0.1 else parts):  # some are a single file
            t = new_id("trk")
            db.execute("INSERT INTO track(id, rec_id, position, path, title) VALUES (?, ?, ?, ?, ?)", (t, rec, i, f"/{t}", f"File {i}"))
            db.execute("INSERT INTO track_comp VALUES (?, 1, ?)", (t, comp))
            n += 1

    def release(name, kind, year, recs, artist=None):
        id = new_id("rel")
        db.execute("INSERT INTO release(id, name) VALUES (?, ?)", (id, name))
        tagging(id, None, tags[kind])
        tagging(id, "year", value=year)
        if artist:
            tagging(id, "artist", artist)
        db.executemany("INSERT INTO release_rec VALUES (?, ?, ?)", [(id, i, r) for i, r in enumerate(recs)])

    songs, sung, albums = [], [], 0
    for i in range(tracks // 10):
        songs.append(new_id("cmp"))
        db.execute("INSERT INTO comp(id, name) VALUES (?, ?)", (songs[-1], f"Song {i}"))
        tagging(songs[-1], "composer", often_first(who))
        tagging(songs[-1], None, tags["popular"])
        tagging(songs[-1], "year", value=rnd.randint(1920, 2020))
    while n < tracks:
        artist, year, recs = often_first(act), rnd.randint(1950, 2020), []
        for song in rnd.sample(songs, 12):
            recs.append(new_id("rec"))
            db.execute("INSERT INTO rec(id, name) VALUES (?, ?)", (recs[-1], f"Recording {n}"))
            tagging(recs[-1], "performer", artist)
            tagging(recs[-1], None, tags[rnd.choice(("live", "studio", "studio"))])
            tagging(recs[-1], "year", value=year)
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


def random_search(check, rnd, tracks):
    """1 to 10 things that are true of some track, broad or narrow."""
    t = rnd.choice(tracks)
    comp = check.plays[t][0]
    facts = [("rec", f) for f in check.facts(check.track[t][0])] + [("comp", f) for c in check.above(comp) for f in check.facts(c)]
    for x, _ in check.on[check.track[t][0]][:1]:
        facts += [("release", f) for f in check.facts(x)] * 2
    conds = []
    for side, (attr, value) in rnd.sample(facts, min(len(facts), rnd.randint(1, 9))):
        if attr == "year":
            conds.append((side, attr, ">", value - rnd.randint(1, 60), 0))
        elif attr != "catalog":
            conds.append((side, attr, "=", value, 0))
    if rnd.random() < 0.25:
        conds.append(("word", None, "", rnd.choice(["artist 12", "composer 3", "work 77", "vocal"]), 0))
    if not conds or rnd.random() < 0.25:
        conds.append(("rec", None, "=", "live", 1))
    return conds


EXAMPLES = {
    "one composer": [("comp", "composer", "=", "Composer 20", 0)],
    "bare word": [("word", None, "", "composer 20", 0)],
    "bare word, by implication": [("word", None, "", "vocal", 0)],
    "composer, minor, rec after 1960, not live": [
        ("comp", "composer", "=", "Composer 5", 0), ("comp", "key", "=", "minor", 0),
        ("rec", "year", ">", 1960, 0), ("rec", None, "=", "live", 1)],
    "artist, classical, studio": [
        ("rec", "performer", "=", "Artist 40", 0), ("comp", None, "=", "classical", 0), ("rec", None, "=", "studio", 0)],
    "one album artist": [("release", "artist", "=", "Artist 40", 0)],
    "live, on a compilation after 1990": [
        ("rec", None, "=", "live", 0), ("release", None, "=", "compilation", 0), ("release", "year", ">", 1990, 0)],
    "ten broad conditions": [
        ("comp", None, "=", "classical", 0), ("comp", None, "=", "orchestral", 0), ("comp", "key", "=", "minor", 0),
        ("comp", "composer", "=", "person", 0), ("comp", "year", ">", 1700, 0), ("comp", "year", "<", 1950, 0),
        ("rec", "conductor", "=", "person", 0), ("rec", None, "=", "studio", 0), ("rec", "year", ">", 1950, 0),
        ("rec", None, "=", "mono", 1)],
    "everything classical": [("comp", None, "=", "classical", 0)],
}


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
    check, rnd, tracks = Check(db), random.Random(7), [r[0] for r in db.execute("SELECT id FROM track ORDER BY rowid")]

    def timed(conds):
        t = clock()
        found = app.search(conds)
        ms = (clock() - t) * 1000
        assert found == check.search(conds), f"wrong result: {conds}"
        return ms, len(found)

    for name, conds in EXAMPLES.items():
        ms, n = timed(conds)
        print(f"{ms:6.0f} ms {n:7,} tracks  {name}")
    runs = sorted(timed(random_search(check, rnd, tracks)) for _ in range(count))
    at = lambda q: f"{runs[min(int(count * q), count - 1)][0]:.0f}"
    print(f"{count} random searches, all correct: median {at(.5)} ms, 95th percentile {at(.95)} ms, slowest {at(1)} ms")


if __name__ == "__main__":
    main()
