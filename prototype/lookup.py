# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Look for what a song may be in MusicBrainz, as musicbrainz.py loaded it, for the notes that describe.py prints on a page.

An agent doesn't use this. It asks the views of musicbrainz.sql, in SQL.
"""
import os
from collections import defaultdict
from pathlib import Path

import duckdb

from mbids import originals

DB = Path(os.environ.get("MUSICBRAINZ") or Path(__file__).parent.parent / "data/musicbrainz.duckdb")
WROTE = ("composer", "librettist", "writer", "arranger", "orchestrator", "translator", "revised by", "reconstructed by")


class Lookup:
    def __init__(self, path=DB):
        self.db = duckdb.connect(str(path), read_only=True, config={"threads": 4})  # many agents ask at once

    def sharing(self):
        """Another one on the same database, for another thread."""
        other = object.__new__(Lookup)
        other.db = self.db.cursor()
        return other

    def all(self, sql, *args):
        return self.db.execute(sql, args).fetchall()

    def plain(self, s):
        return self.all("SELECT amusic.plain(?)", s)[0][0]

    def people(self, person):
        """Ids of artists by a full or a last name."""
        p = self.plain(person)
        return [r[0] for r in self.all("""SELECT id FROM artist WHERE plain = ? OR plain LIKE '% ' || ?
            UNION SELECT artist_id FROM artist_alias WHERE plain = ? OR plain LIKE '% ' || ?""", p, p, p, p)]

    def span(self, a, b):
        return "" if not (a or b) else f" ({a})" if a == b or not b else f" ({a or '?'}-{b})"

    def credits(self, table, key, id, order=()):
        by = defaultdict(list)
        detail = "detail" if table != "work_credit" else "NULL"
        for role, detail, artist, a, b in self.all(f"SELECT DISTINCT role, {detail}, artist, begin_year, end_year FROM {table} WHERE {key} = ? AND amusic.performs(role) ORDER BY ALL", id):
            by[role].append(artist + (f" [{detail}]" if detail else "") + self.span(a, b))
        rank = lambda r: (order.index(r) if r in order else 99, r)
        return [f"{role}: {', '.join(by[role][:14])}" + (f" and {len(by[role]) - 14} more" if len(by[role]) > 14 else "") for role in sorted(by, key=rank)]

    def originals(self, id):
        return [f"{relation if relation == 'based on' else relation + ' of'}: {name}" + (f", by {', '.join(by.values())}" if by else "") for relation, name, by in originals(self.all, id)]

    def works(self, name, person=None, limit=5):
        """The likeliest works of that name: by that person, and recorded the most."""
        p = self.plain(name)
        ids = self.people(person) if person else []
        return self.db.execute("""
            WITH whose AS (SELECT DISTINCT work_id FROM work_credit WHERE list_contains($ids::BIGINT[], artist_id)),
            named AS (
                SELECT id AS work_id, plain FROM work WHERE (NOT $asked OR id IN (SELECT work_id FROM whose)) AND (plain = $name OR plain LIKE $name || ' %' OR (length($name) > 4 AND contains(plain, $name)))
                UNION ALL SELECT work_id, plain FROM work_alias WHERE (NOT $asked OR work_id IN (SELECT work_id FROM whose)) AND (plain = $name OR plain LIKE $name || ' %')),
            best AS (SELECT work_id, max(CASE WHEN plain = $name THEN 2 WHEN plain LIKE $name || ' %' THEN 1 ELSE 0 END) AS fit FROM named GROUP BY 1)
            SELECT w.id, w.name, w.kind, w.key, w.comment, (SELECT count(*) FROM recording_work r WHERE r.work_id = w.id) AS n
            FROM best b JOIN work w ON w.id = b.work_id LEFT JOIN whose ON whose.work_id = w.id
            WHERE NOT $asked OR whose.work_id IS NOT NULL
            ORDER BY fit DESC,  -- a whole work is often called "Tosca, op. 1", so failing the exact name, prefer what has parts and is no part
                fit < 2 AND EXISTS (SELECT 1 FROM work_link l WHERE l.work_id = w.id AND l.relation = 'parts')
                AND NOT EXISTS (SELECT 1 FROM work_link l JOIN work_credit c ON c.work_id = l.work_id WHERE l.other_id = w.id AND l.relation = 'parts' AND NOT EXISTS (SELECT 1 FROM work u WHERE u.id = l.work_id AND u.plain NOT LIKE '%' || $name || '%')) DESC,
                n DESC LIMIT $limit""", {"name": p, "ids": ids, "asked": bool(person), "limit": limit}).fetchall()

    def versions(self, name, person):
        """Whole works of that name by that person, of which the comment names a version or an edition: [(id, name, comment)]"""
        p = self.plain(name)
        return self.all("""SELECT DISTINCT w.id, w.name, w.comment FROM work w JOIN work_credit c ON c.work_id = w.id
            WHERE list_contains(?::BIGINT[], c.artist_id) AND regexp_matches(w.comment, 'version|compl|\\bed\\.|edition|reconstr|revis', 'i')
            AND (w.plain = ? OR starts_with(w.plain, ? || ' ') OR EXISTS (SELECT 1 FROM work_alias a WHERE a.work_id = w.id AND (a.plain = ? OR starts_with(a.plain, ? || ' '))))
            AND NOT EXISTS (SELECT 1 FROM work_link l WHERE l.other_id = w.id AND l.relation = 'parts') ORDER BY 1 LIMIT 8""", self.people(person), p, p, p, p)

    def release(self, name, person):
        """The album of that name with the most credits, and who is on it."""
        p, who = self.plain(name), self.plain(person or "")
        out = []
        for id, title, artist, year in self.all("""SELECT id, name, artist, year FROM release WHERE (plain = ? OR contains(plain, ?)) AND contains(amusic.plain(artist), ?)
                ORDER BY plain = ? DESC, (SELECT count(*) FROM track t JOIN recording_credit c USING (recording_id) WHERE t.release_id = release.id) DESC, year LIMIT 1""", p, p, who, p):
            out.append(f"{title} - {artist}  mb {id}" + (f", released {year}" if year else "") + f", {self.all('SELECT count(*) FROM track WHERE release_id = ?', id)[0][0]} tracks")
            out += self.credits("release_credit", "release_id", id)
            by = defaultdict(list)
            for role, a, detail, b, y in self.all("""SELECT DISTINCT role, artist, detail, begin_year, end_year FROM track t JOIN recording_credit c USING (recording_id)
                    WHERE release_id = ? AND amusic.performs(role) ORDER BY ALL""", id):
                by[role].append(a + (f" [{detail}]" if detail else "") + self.span(b, y))
            out += [f"{role}: {', '.join(v[:30])}" for role, v in by.items()]
            others = self.all("""SELECT id, year, (SELECT count(*) FROM track WHERE release_id = r.id) AS n FROM release r
                WHERE plain = amusic.plain(?) AND artist = ? AND id <> ? ORDER BY year NULLS LAST, id LIMIT 8""", title, artist, id)
            out += [f"other editions: {', '.join(f'mb {i} ({y or chr(63)}, {n} tracks)' for i, y, n in others)}"] if others else []
        return out
