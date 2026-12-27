# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Look something up in MusicBrainz, as musicbrainz.py loaded it.

    lookup.py work NAME [PERSON]          who wrote it, what it is part of, and its main parts
    lookup.py parts NAME [PERSON]         all its parts: every act, scene, aria and movement
    lookup.py recording NAME [PERFORMER]  who performed it, when, and which work it is
    lookup.py release NAME [ARTIST]       an album: who is on it, in what role, and when it was recorded
    lookup.py tracks NAME [ARTIST]        its tracks, and who plays on which
    lookup.py -                           many at once: a line for each, such as: work | Tosca | Puccini

mb is the entry's number, to say which one you mean. Case, accents and punctuation don't matter. MusicBrainz is written by volunteers, so it has gaps and
mistakes: a work that several entries describe the same way is surer than one with a single odd entry.
"""
import os, re, sys
from collections import defaultdict
from pathlib import Path

import duckdb

from mbids import originals

DB = Path(os.environ.get("MUSICBRAINZ") or Path(__file__).parent.parent / "data/musicbrainz.duckdb")
BEHIND = {"producer", "sound", "balance", "engineer", "mix", "mastering", "recording", "editor", "audio", "programming", "art direction", "photography",
          "design/illustration", "liner notes", "misc", "phonographic copyright", "copyright", "design", "graphic design", "booklet editor", "publishing"}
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
        return self.all("SELECT plain(?)", s)[0][0]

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
        for role, detail, artist, a, b in self.all(f"SELECT DISTINCT role, {detail}, artist, begin_year, end_year FROM {table} WHERE {key} = ? ORDER BY ALL", id):
            if role not in BEHIND:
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
            WITH named AS (
                SELECT id AS work_id, plain FROM work WHERE plain = $name OR plain LIKE $name || ' %' OR (length($name) > 4 AND contains(plain, $name))
                UNION ALL SELECT work_id, plain FROM work_alias WHERE plain = $name OR plain LIKE $name || ' %'),
            best AS (SELECT work_id, max(CASE WHEN plain = $name THEN 2 WHEN plain LIKE $name || ' %' THEN 1 ELSE 0 END) AS fit FROM named GROUP BY 1),
            whose AS (SELECT DISTINCT work_id FROM work_credit WHERE list_contains($ids::BIGINT[], artist_id))
            SELECT w.id, w.name, w.kind, w.key, w.comment, (SELECT count(*) FROM recording_work r WHERE r.work_id = w.id) AS n
            FROM best b JOIN work w ON w.id = b.work_id LEFT JOIN whose ON whose.work_id = w.id
            WHERE NOT $asked OR whose.work_id IS NOT NULL
            ORDER BY fit DESC,  -- a whole work is often called "Tosca, op. 1", so failing the exact name, prefer what has parts and is no part
                fit < 2 AND EXISTS (SELECT 1 FROM work_link l WHERE l.work_id = w.id AND l.relation = 'parts')
                AND NOT EXISTS (SELECT 1 FROM work_link l JOIN work_credit c ON c.work_id = l.work_id WHERE l.other_id = w.id AND l.relation = 'parts' AND NOT EXISTS (SELECT 1 FROM work u WHERE u.id = l.work_id AND u.plain NOT LIKE '%' || $name || '%')) DESC,
                n DESC LIMIT $limit""", {"name": p, "ids": ids, "asked": bool(person), "limit": limit}).fetchall()

    def tree(self, id, depth, indent="    "):
        out = []
        for child, name, key in self.all("SELECT w.id, w.name, w.key FROM work_link l JOIN work w ON w.id = l.other_id WHERE l.work_id = ? AND l.relation = 'parts' ORDER BY l.position, w.id", id)[:40]:
            out.append(f"{indent}{name}" + (f" [{key}]" if key else ""))
            if depth > 1:
                out += self.tree(child, depth - 1, indent + "  ")
        return out

    def parts(self, name, person=None):
        found = self.works(name, person, 1)
        return [f"PARTS of {found[0][1]}"] + (self.tree(found[0][0], 3) or ["  it has none here"]) if found else ["  nothing of that name"]

    def work(self, name, person=None, limit=3):
        found = self.works(name, person, limit)
        if not found and person:
            return self.work(name, None, limit) + [f"  (nothing of that name by {person})"]
        out = []
        for i, (id, title, kind, key, comment, n) in enumerate(found):
            out.append(f"WORK {title}" + "".join(f" [{x}]" for x in (kind, key, comment) if x) + f"  mb {id}, recorded {n} times")
            out += ["  " + c for c in self.credits("work_credit", "work_id", id, WROTE)]
            for relation, other in self.all("""SELECT l.relation, w.name FROM work_link l JOIN work w ON w.id = l.work_id WHERE l.other_id = ? AND l.relation IN ('parts', 'other version') ORDER BY 1, 2 LIMIT 3""", id):
                out.append(f"  {'part of' if relation == 'parts' else 'other version of'}: {other}")
            out += ["  " + line for line in self.originals(id)]
            if first := self.all("SELECT min(first_released) FROM recording JOIN recording_work ON recording_id = id WHERE work_id = ?", id)[0][0]:
                out.append(f"  first release of any recording: {first}")
            if i == 0:
                out += (["  parts:"] + t[:14] + (["    ..."] if len(t) > 14 else [])) if (t := self.tree(id, 1)) else []
        return out or ["  nothing of that name"]

    def recording(self, name, person=None, limit=4):
        p, who = self.plain(name), self.plain(person or "")
        out = []
        for id, title, artist, ms, comment, year in self.all("""SELECT r.id, r.name, r.artist, r.ms, r.comment, r.first_released FROM recording r
                WHERE (r.plain = ? OR r.plain LIKE ? || ' %') AND (contains(plain(r.artist), ?) OR EXISTS (SELECT 1 FROM recording_credit c WHERE c.recording_id = r.id AND contains(plain(c.artist), ?)))
                ORDER BY (SELECT count(*) FROM recording_credit c WHERE c.recording_id = r.id) DESC, r.first_released LIMIT ?""", p, p, who, who, limit):
            out.append(f"RECORDING {title} - {artist}" + (f" [{comment}]" if comment else "") + (f" {ms // 60000}:{ms // 1000 % 60:02}" if ms else "") + (f"  first released {year}" if year else ""))
            out += ["  " + c for c in self.credits("recording_credit", "recording_id", id)]
            out += [f"  plays: {w}" + (f" [{d}]" if d else "") + self.span(a, b) for w, d, a, b in self.all(
                "SELECT w.name, r.detail, r.begin_year, r.end_year FROM recording_work r JOIN work w ON w.id = r.work_id WHERE recording_id = ?", id)]
            on = self.all("SELECT DISTINCT l.id, l.name, l.year FROM track t JOIN release l ON l.id = t.release_id WHERE t.recording_id = ? ORDER BY l.year NULLS LAST, l.id LIMIT 4", id)
            out += [f"  on the release: {', '.join(f'{n} (mb {i}, {y or chr(63)})' for i, n, y in on)}"] if on else []
        return out or ["  nothing of that name" + (f" with {person}" if person else "")]

    def tracks(self, name, person=None):
        return self.release(name, person, tracks=True)

    def release(self, name, person=None, limit=1, tracks=False):
        p, who = self.plain(name), self.plain(person or "")
        out = []
        for id, title, artist, year in self.all("""SELECT id, name, artist, year FROM release WHERE (plain = ? OR contains(plain, ?)) AND contains(plain(artist), ?)
                ORDER BY plain = ? DESC, (SELECT count(*) FROM track t JOIN recording_credit c USING (recording_id) WHERE t.release_id = release.id) DESC, year LIMIT ?""", p, p, who, p, limit):
            on = self.all("SELECT disc, position, name, recording_id FROM track WHERE release_id = ? ORDER BY 1, 2", id)
            out.append(f"RELEASE {title} - {artist}  mb {id}" + (f", released {year}" if year else "") + f", {len(on)} tracks")
            out += ["  " + c for c in self.credits("release_credit", "release_id", id)]
            who_plays = {r: {(role, a + (f" [{detail}]" if detail else "") + self.span(b, y)) for role, detail, a, b, y in self.all(
                "SELECT role, detail, artist, begin_year, end_year FROM recording_credit WHERE recording_id = ?", r) if role not in BEHIND} for *_, r in on}
            all_of_it = set.intersection(*who_plays.values()) if tracks and who_plays else set().union(*who_plays.values())
            by = defaultdict(list)
            for role, a in sorted(all_of_it):
                by[role].append(a)
            out += [f"  on {'all' if tracks else 'its'} tracks, {role}: {', '.join(v[:30])}" for role, v in by.items()]
            if tracks and any(who_plays.values()) and (silent := sum(not who_plays[r] for *_, r in on)):
                out.append(f"  it doesn't say who plays on {silent} of the {len(on)} tracks, where there is no line below them")
            before = None
            for d, n, t, r in on[:90] if tracks else ():
                out.append(f"    {d}.{n} {t}")
                if (here := who_plays[r] - all_of_it) and here != before:
                    out.append(f"        with {', '.join(sorted(a for _, a in here))}")
                elif here:
                    out.append("        with the same")
                before = here
            others = self.all("""SELECT id, year, (SELECT count(*) FROM track WHERE release_id = r.id) AS n FROM release r
                WHERE plain = plain(?) AND artist = ? AND id <> ? ORDER BY year NULLS LAST, id LIMIT 8""", title, artist, id)
            out += [f"  other editions: {', '.join(f'mb {i} ({y or chr(63)}, {n} tracks)' for i, y, n in others)}"] if others else []
        return out or ["  nothing of that name" + (f" with {person}" if person else "")]

    def ask(self, kind, name, person=None):
        if kind not in ("work", "parts", "recording", "release", "tracks"):
            return [f"  ask for a work, parts, a recording, a release or tracks, not {kind}"]
        return getattr(self, kind)(name, person or None)


if __name__ == "__main__":
    args = sys.argv[1:]
    if not args or args[0] in ("-h", "--help") or args != ["-"] and len(args) < 2:
        sys.exit(__doc__)
    lookup = Lookup()
    asks = [re.split(r"\s*\|\s*", line.strip()) for line in sys.stdin if line.strip()] if args == ["-"] else [args]
    for ask in asks:
        if len(asks) > 1:
            print(f"\n=== {' | '.join(ask)}")
        print(*lookup.ask(*ask[:3]) if len(ask) > 1 else ["  needs a kind and a name, such as: work | Tosca"], sep="\n")
