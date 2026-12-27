# /// script
# requires-python = ">=3.10"
# dependencies = ["jsonschema", "pyyaml", "duckdb==1.5.2"]
# ///
"""Check a batch of metadata, and import it if it has no errors. METADATA_GUIDE.md explains batches.

    uv run prototype/import_batch.py [--show] [--yes] data/batches/NAME

NAME is a folder of YAML files that make one batch, or one such file. This is a dry run, unless you
say --yes. The songs come from NAME.songs.jsonl: see batch_songs.py. A batch can also be NAME.json,
which is what the YAML is turned into: see batch_yaml.py.
"""
import argparse, json, re, sqlite3, sys
from collections import Counter, defaultdict
from pathlib import Path

import jsonschema

import batch_yaml
from mbids import DB as MUSICBRAINZ, MusicBrainz, plain
from vocabulary import inheritable, new_id

HERE = Path(__file__).parent
SCHEMA = json.loads((HERE / "batch.schema.json").read_text())
KINDS = SCHEMA["$defs"]["newTag"]["properties"]["kind"]["enum"]
WHO = ("person", "group")


def distance(a, b):
    """How many letters to add, drop or change to turn a into b."""
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        last, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            last, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, last + (x != y))
    return row[-1]


def alike(a, b, words=False):
    """Could these be two spellings of one name? With words, Solti is like Georg Solti."""
    a, b = plain(a), plain(b)
    if a == b:
        return True
    if re.findall(r"\d+", a) != re.findall(r"\d+", b):  # Symphony No. 5 and No. 6
        return False
    if words and (set(a.split()) < set(b.split()) or set(b.split()) < set(a.split())):
        return True
    most = max(1, min(len(a), len(b)) // 4)
    return min(len(a), len(b)) > 3 and abs(len(a) - len(b)) <= most and distance(a, b) <= most


def parse(ref):
    """person:Georg Solti is ("person", "Georg Solti"), and christmas is (None, "christmas")."""
    kind, colon, name = ref.partition(":")
    return (kind, name.strip()) if colon and kind in KINDS else (None, ref)


def spell(tag):
    return f"{tag[0]}:{tag[1]}" if tag[0] else tag[1]


class Work:
    def __init__(self, id, name, root=None, order=0):
        self.id, self.name, self.root, self.order = id, name, root or self, order
        self.parts, self.tags, self.attrs, self.played = [], set(), {}, False

    def all(self):
        return [self] + [c for p in self.parts for c in p.all()]


class Made:
    """A rec that was just added. A fact is (attribute or None, tag or value)."""
    def __init__(self, at, own, facts, song=None, plays=(), missing=False):
        self.at, self.own, self.facts, self.song, self.plays, self.missing = at, own, facts, song, plays, missing


class Batch:
    """Does the import on db, and leaves it to the caller to commit or not."""

    def __init__(self, db, songs, media, partial=False):
        self.db, self.songs, self.media, self.partial = db, songs, media, partial
        self.found, self.lines = [], []     # diagnostics, and the preview
        self.tags = {(kind, name): id for id, kind, name in db.execute("SELECT id, kind, name FROM tag")}
        self.attrs = {name: (id, kind) for id, name, kind in db.execute("SELECT id, name, kind FROM attr")}
        self.single = {name for name, in db.execute("SELECT name FROM attr WHERE single")}
        self.goes_down = {name for name, in db.execute("SELECT name FROM attr WHERE inheritable")}
        self.goes_down |= {(kind, name) for kind, name in db.execute("SELECT kind, name FROM tag WHERE inheritable")}
        self.implied = defaultdict(set)
        names = {id: tag for tag, id in self.tags.items()}
        for a, b in db.execute("SELECT tag_id, implies_id FROM tag_implies"):
            self.implied[names[a]].add(names[b])
        self.old_tags, self.used, self.new_tags = set(self.tags), set(), {}
        self.works, self.count = {}, Counter()

    def error(self, at, message):
        self.found.append(("error", at, message))

    def warn(self, at, message):
        self.found.append(("warning", at, message))

    def insert(self, at, table, **columns):
        """The schema has rules of its own. If it refuses, that is an error."""
        try:
            self.db.execute(f"INSERT INTO {table}({', '.join(columns)}) VALUES ({', '.join('?' * len(columns))})", [*columns.values()])
            return True
        except sqlite3.IntegrityError as e:
            self.error(at, str(e))

    def run(self, spec):
        errors = sorted(jsonschema.Draft202012Validator(SCHEMA).iter_errors(spec), key=lambda e: [str(p) for p in e.absolute_path])
        for e in errors:
            e = jsonschema.exceptions.best_match([e])
            at = "".join(f"[{p}]" if isinstance(p, int) else f".{p}" for p in e.absolute_path).lstrip(".")
            self.error(at or "the file", e.message[:300])
        if errors:
            return
        self.add_tags(spec.get("tags", []))
        for i, work in enumerate(spec.get("works", [])):
            self.add_root(f"works[{i}]", work)
        for i, rec in enumerate(spec["recs"]):
            made = self.add_rec(f"recs[{i}]", rec)
            if made and made.song:
                self.check_tracks(made.at, [made])
        self.check_songs(spec)
        for tag, at in self.new_tags.items():
            if tag not in self.used:
                self.warn(at, f"nothing uses the new tag {spell(tag)}")
        for at, work in self.works.values():
            silent = [c.name for c in work.all() if not c.parts and not c.played]
            if silent:
                self.warn(at, f"no track plays {len(silent)} part{'s' * (len(silent) > 1)} of {work.name}: {', '.join(silent)}"[:300])

    def name_people(self, credited):
        """A person's MBID follows from the entries of what they made: whoever is credited there by this name."""
        id, _ = self.attrs["mbid"]
        for tag in sorted(t for t in self.used if t[0] in WHO):
            gids, node = credited.get(plain(tag[1]), ()), self.tags[tag]
            known = self.db.execute("SELECT value FROM tagging WHERE node_id = ? AND attr_id = ?", (node, id)).fetchone()
            if len(gids) > 1:
                self.warn(spell(tag), f"MusicBrainz has {len(gids)} people of this name on these works, so neither id is stored")
            elif gids and known and known[0] not in gids:
                self.warn(spell(tag), "is someone else in MusicBrainz than the one in the library. Are there two people of this name?")
            elif gids and not known:
                self.insert(spell(tag), "tagging", node_id=node, attr_id=id, value=next(iter(gids)))
                self.count["people found in MusicBrainz"] += 1

    # Tags -------------------------------------------------------------

    def ups(self, tag):
        """All that a tag implies, itself left out."""
        seen, todo = set(), [tag]
        while todo:
            new = self.implied[todo.pop()] - seen
            seen |= new
            todo += new
        return seen

    def add_tags(self, tags):
        for i, t in enumerate(tags):
            at, tag = f"tags[{i}]", (t.get("kind"), t["name"])
            if tag in self.new_tags:
                self.error(at, f"{spell(tag)} is in this file twice")
                continue
            if tag in self.tags:
                self.warn(at, f"{spell(tag)} is already in the library, so this entry is ignored. Leave it out")
                self.used.add(tag)
                continue
            for other in self.tags:
                same_sort = tag[0] == other[0] or tag[0] in WHO and other[0] in WHO or None in (tag[0], other[0])
                if same_sort and alike(tag[1], other[1], words=tag[0] in WHO and other[0] in WHO):
                    self.warn(at, f"the new tag {spell(tag)} is a lot like {spell(other)}, "
                                  f"{'in the library' if other in self.old_tags else 'also new'}. Are they the same?")
            if tag[0] == "person" and " " in tag[1] and "sort_name" not in t:
                self.warn(at, f"{spell(tag)} has no sort_name, like \"Mahler, Gustav\"")
            self.tags[tag], self.new_tags[tag] = new_id("tag"), at
            down = inheritable(*tag)
            if down:
                self.goes_down.add(tag)
            self.insert(at, "tag", id=self.tags[tag], kind=tag[0], name=tag[1], sort_name=t.get("sort_name"), inheritable=down, notes=t.get("notes"))
        for i, t in enumerate(tags):
            at, tag = f"tags[{i}]", (t.get("kind"), t["name"])
            if self.new_tags.get(tag) != at:
                continue
            for ref in t.get("implies", []):
                if (to := self.tag(f"{at}.implies", ref)) and self.insert(
                        f"{at}.implies", "tag_implies", tag_id=self.tags[tag], implies_id=self.tags[to]):
                    self.implied[tag].add(to)
            self.say(at, self.tags[tag], t)

    def tag(self, at, ref):
        tag = parse(ref)
        if tag in self.tags:
            self.used.add(tag)
            return tag
        near = sorted((t for t in self.tags if alike(t[1], tag[1], words=True)), key=lambda t: distance(plain(t[1]), plain(tag[1])))[:3]
        self.error(at, f"no tag {spell(tag)}" + (f". Did you mean {' or '.join(map(spell, near))}?" if near else ". Use another, or add it to tags"))

    def say(self, at, node, thing):
        """Add the tags and attributes of a node. Returns (tags, attributes), for further checks."""
        said, attrs = {}, defaultdict(list)
        for i, t in enumerate(thing.get("tags", [])):
            t = t if isinstance(t, dict) else {"tag": t, "note": None}
            if tag := self.tag(f"{at}.tags[{i}]", t["tag"]):
                said[tag] = f"{at}.tags[{i}]", t["note"]
        for tag, (where, note) in said.items():
            if by := next((t for t in said if tag in self.ups(t)), None):
                self.warn(where, f"{spell(tag)} is implied by {spell(by)}. Leave it out")
                continue
            if tag == (None, "needs review") and not note:
                self.warn(where, "needs review has no note to say why")
            self.insert(where, "tagging", node_id=node, tag_id=self.tags[tag], note=note)
        for name, values in thing.get("attrs", {}).items():
            where = f"{at}.attrs.{name}"
            if name not in self.attrs:
                self.error(where, f"no attribute {name}. There are: {', '.join(self.attrs)}")
                continue
            id, kind = self.attrs[name]
            for v in values if isinstance(values, list) else [values]:
                v, note = (v["value"], v["note"]) if isinstance(v, dict) else (v, None)
                if kind != "tag":
                    self.insert(where, "tagging", node_id=node, attr_id=id, value=v, note=note)
                elif not isinstance(v, str):
                    self.error(where, f"{name} takes a tag, not {v}")
                    continue
                elif tag := self.tag(where, v):
                    v = tag
                    self.insert(where, "tagging", node_id=node, attr_id=id, tag_id=self.tags[tag], note=note)
                else:
                    continue
                attrs[name].append(v)
        for kind in ("key", "period"):
            if len(some := [spell(t) for t in said if t[0] == kind]) > 1:
                self.warn(at, f"more than one {kind}: {', '.join(some)}")
        self.count["taggings"] += len(said) + sum(map(len, attrs.values()))
        return set(said), attrs

    def show(self, depth, name, tags=(), attrs=None, thing=None):
        """Add a line to the preview, and under it the notes, which are where doubts are written down."""
        facts = [spell(t) for t in sorted(tags, key=spell)] + [
            f"{k}={spell(v) if isinstance(v, tuple) else v}" for k, vs in (attrs or {}).items() for v in vs]
        self.lines.append("  " * depth + name + (f"   [{', '.join(facts)}]" if facts else ""))
        thing = thing or {}
        notes = [("", thing.get("notes"))] + [(t["tag"], t["note"]) for t in thing.get("tags", []) if isinstance(t, dict)]
        for attr, values in thing.get("attrs", {}).items():
            notes += [(f"{attr}={v['value']}", v["note"]) for v in (values if isinstance(values, list) else [values]) if isinstance(v, dict)]
        self.lines += ["  " * depth + "    note: " + (f"{about}: " if about else "") + note for about, note in notes if note]

    # Works ------------------------------------------------------------

    def add_root(self, at, w):
        work = self.add_work(at, w)
        if w["ref"] in self.works:
            self.error(at, f"the ref {w['ref']} is used twice")
        self.works[w["ref"]] = at, work
        for i, c in enumerate(work.all()):
            c.root, c.order = work, i
        every = work.tags.union(*map(self.ups, work.tags))
        if "composer" not in w.get("attrs", {}):
            self.warn(at, f"{work.name} has no composer")
        if not any(t[0] == "type" for t in work.tags):
            self.warn(at, f"{work.name} has no type, such as type:symphony or type:song. Leave it like that if none fits")
        if ("genre", "classical") in every and not any(t[0] == "period" for t in every):
            self.warn(at, f"{work.name} is classical, but has no period")
        if not work.attrs.get("composed"):
            self.warn(at, f"{work.name} has no composed date")
        for composer in work.attrs.get("composer", ()):
            for id, name in self.db.execute("""SELECT c.id, c.name FROM tagging g JOIN work c ON c.id = g.node_id
                    WHERE g.attr_id = ? AND g.tag_id = ? AND c.id <> ?""", (self.attrs["composer"][0], self.tags[composer], work.id)):
                if alike(name, work.name):
                    self.warn(at, f"{composer[1]} already has a work called {name} ({id}). If it is the same one, use that. "
                                  "If this is another version, say so in the name")

    def add_work(self, at, c, parent=None, position=None, depth=0):
        work = Work(new_id("wrk"), c["name"])
        self.count["parts" if parent else "works"] += 1
        self.insert(at, "work", id=work.id, parent_id=parent, position=position, name=c["name"], notes=c.get("notes"))
        work.tags, work.attrs = self.say(at, work.id, c)
        for tag in work.tags:
            if tag[0] in WHO:
                self.warn(at, f"{spell(tag)} is on a work with no attribute. Is it the composer, or does it belong on a recording?")
        self.show(depth, f"{position}. {work.name}" if parent else f"{c['ref']}: {work.name}", work.tags, work.attrs, c)
        for i, p in enumerate(c.get("parts", []), 1):
            work.parts.append(self.add_work(f"{at}.parts[{i - 1}]", p, work.id, i, depth + 1))
        return work

    def work(self, at, ref):
        """The work a ref is about. If it is in the library, only a few checks can be made."""
        if ref.startswith("wrk_"):
            if row := self.db.execute("SELECT name FROM work WHERE id = ?", (ref,)).fetchone():
                return Work(ref, row[0])
            return self.error(at, f"no work {ref} in the library")
        name, *path = ref.split("/")
        if name not in self.works:
            return self.error(at, f"no work with the ref {name} in this file")
        work = self.works[name][1]
        for n in map(int, path):
            if n > len(work.parts):
                return self.error(at, f"{ref}: {work.name} has {len(work.parts) or 'no'} parts")
            work = work.parts[n - 1]
        return work

    # Recs -------------------------------------------------------------

    def add_rec(self, at, r, parent=None, position=None, depth=0, above=frozenset()):
        """Add it with everything in it. above: the facts that hold for all that it is in."""
        song, plays = None, []
        if "song" in r:
            if not (song := self.add_asset(at, r["song"])):
                return
        missing = r.get("missing", False)
        if song or missing:
            plays = [c for j, ref in enumerate(r["plays"]) if (c := self.work(f"{at}.plays[{j}]", ref))]
        id = new_id("rec")
        self.count["tracks" if song else "missing tracks" if missing else "parts of recordings" if parent else "recordings"] += 1
        self.insert(at, "rec", id=id, parent_id=parent, position=position, name=r.get("name"), notes=r.get("notes"), asset_id=song and song["id"])
        tags, attrs = self.say(at, id, r)
        for tag in tags:
            if tag[0] in WHO:
                self.warn(at, f"{spell(tag)} is on a recording with no attribute. Is it a performer?")
            if tag[0] in ("type", "period", "key"):
                self.warn(at, f"{spell(tag)} is on a recording. Doesn't it belong on the work?")
        own = {(None, t) for t in tags if t in self.goes_down} | {(a, v) for a, vs in attrs.items() if a in self.goes_down for v in vs}
        for fact in sorted(own & above, key=str):
            self.warn(at, f"{self.fact(fact)} is true of all that this is in, and said there. Leave it out here")
        facts = {f for f in above if f[0] not in self.single or f[0] not in attrs} | own
        if song:
            self.show(depth, f"\"{song['name']}\" → {' + '.join(c.name for c in plays) or 'nothing'}", tags, attrs, r)
            self.add_plays(at, id, plays)
            if not r["plays"] and (None, "commentary") not in facts:
                self.warn(at, f"\"{song['name']}\" plays nothing. That is right for applause, talk and commentary, and nothing else")
            return Made(at, own, facts, song, plays)
        if missing:
            self.show(depth, f"missing: {r.get('name') or 'unknown'} → {' + '.join(c.name for c in plays) or 'nothing known'}", tags, attrs, r)
            self.add_plays(at, id, plays)
            return Made(at, own, facts, None, plays, True)
        self.show(depth, f"recording {r['name']}" if r.get("name") else "part", tags, attrs, r)
        made = [self.add_rec(f"{at}.parts[{i}]", p, id, i, depth + 1, facts) for i, p in enumerate(r["parts"])]
        self.check_tracks(at, made)
        ours = [m for m in made if not (m and m.missing)]
        if len(ours) > 1 and all(ours):
            for fact in sorted(set.intersection(*(m.own for m in ours)), key=str):
                self.warn(at, f"{self.fact(fact)} is said of everything in this. Say it once, of the whole")
        return Made(at, own, facts)

    def fact(self, fact):
        attr, v = fact
        v = spell(v) if isinstance(v, tuple) else v
        return f"{attr} {v}" if attr else v

    def add_asset(self, at, ref):
        if not (song := self.songs.get(ref)):
            return self.error(at, f"no song {ref} in this batch")
        if "id" in song:
            return self.error(at, f"the song {ref} is used twice")
        song["id"], path = None, self.media / song["path"]
        if not path.exists():
            return self.error(at, f"no file {path}")
        if self.db.execute("SELECT 1 FROM asset WHERE path = ?", (song["path"],)).fetchone():
            return self.error(at, f"\"{song['name']}\" is already in the library")
        song["id"] = new_id("ast")
        self.insert(at, "asset", id=song["id"], path=song["path"], mtime=path.stat().st_mtime_ns, title=song["name"], duration_ms=song.get("ms"))
        return song

    def add_plays(self, at, id, plays):
        for j, work in enumerate(plays):
            if self.db.execute("SELECT 1 FROM work WHERE parent_id = ?", (work.id,)).fetchone():
                self.error(at, f"plays {work.name}, which has parts. List the parts it plays instead, all of them if it plays the whole")
            else:
                self.insert(f"{at}.plays[{j}]", "rec_work", rec_id=id, position=j, work_id=work.id)
            work.played = True

    def check_tracks(self, at, made):
        """What looks odd about the tracks right under one rec. Those that play one work are one performance."""
        performances, last = {}, None
        for i, track in enumerate(m for m in made if not (m and m.missing)):
            if not track or not track.song:
                last = None
                continue
            song = track.song
            place = song.get("album"), (song.get("disc", 0), song.get("track", 0))
            if last and last[0] != place[0]:
                self.warn(track.at, f"\"{song['name']}\" is from another album than the track before it. Do they belong together?")
            elif last and place[1] < last[1]:
                self.warn(track.at, f"\"{song['name']}\" comes before the previous track on its album")
            last = place
            for work in track.plays:
                before = performances.setdefault(work.root.id, [])
                if before:
                    j, _, other = before[-1]
                    if work.order < other.order:
                        self.warn(track.at, f"plays {work.name} after {other.name}, but it comes before it in {work.root.name}. If this is another performance, give each a part of its own")
                    elif work is other and i > j + 1:
                        self.warn(track.at, f"plays {work.name} again, after other tracks. If this is another performance, give each a part of its own")
                before.append((i, track, work))
        for tracks in performances.values():
            work, facts = tracks[0][2].root, [t.facts for _, t, _ in tracks]
            of = lambda attr: {frozenset(v for a, v in f if a == attr) for f in facts}
            if not any(a in ("conductor", "soloist", "vocalist", "performer") for f in facts for a, _ in f):
                self.warn(at, f"the recording of {work.name} has no performers")
            dates = sorted({str(d) for some in of("recorded") for d in some})
            if not dates:
                self.warn(at, f"the recording of {work.name} has no recorded date")
            if len(of("recorded")) > 1 or len(of("conductor")) > 1:
                self.warn(at, f"some tracks of {work.name} have another date or conductor. If those are two performances, give each a part of its own")
            composed = [d for d in work.attrs.get("composed", ()) if isinstance(d, str)]
            if len(kinds := {frozenset(v for a, v in f if a is None and v[0] == "variant") for f in facts}) > 1:
                some = sorted({v[1] for k in kinds for v in k})
                self.error(at, f"only some tracks of {work.name} are {', '.join(some)}, but the app takes them all for one performance. Give each version a part of its own")
            if composed and dates and dates[0][:4] < composed[0][:4]:
                self.warn(at, f"recorded {dates[0]}, before {work.name} was composed in {composed[0]}")

    def check_songs(self, spec):
        """Every song is on one track, or skipped for a reason."""
        for i, s in enumerate(spec.get("skip", [])):
            song = self.songs.get(s["song"])
            if not song:
                self.error(f"skip[{i}]", f"no song {s['song']} in this batch")
            elif "id" in song:
                self.error(f"skip[{i}]", f"the song {s['song']} is also used, or skipped twice")
            else:
                song["id"] = None
                self.count["skipped"] += 1
        for song in self.songs.values():
            if "id" not in song and not self.partial:
                self.error("the file", f"the song {song['song']} is missing: \"{song['name']}\", on {song.get('album')}")


def main():
    parser = argparse.ArgumentParser(description="Check a batch of metadata, and import it if it has no errors.")
    parser.add_argument("batch", type=Path, help="a folder of YAML files, or a YAML or JSON file")
    parser.add_argument("--songs", type=Path, help="its songs, if they aren't in NAME.songs.jsonl")
    parser.add_argument("-y", "--yes", action="store_true", help="import it, if there are no errors")
    parser.add_argument("--partial", action="store_true", help="a dry run of one that isn't finished: don't mind the songs it leaves out")
    parser.add_argument("--up-to", type=int, metavar="N", help="only the first N songs are described yet")
    parser.add_argument("--from-page", metavar="FILE", help="somebody else wrote the files before this one: only say what is wrong in them, not what is odd or open")
    parser.add_argument("--show", action="store_true", help="print everything that would be imported")
    parser.add_argument("--library", type=Path, default=HERE.parent / "data/library.db")
    parser.add_argument("--media", type=Path, default=Path("~/Desktop/amusic/AJGiTunes"), help="the media root")
    parser.add_argument("--musicbrainz", type=Path, default=MUSICBRAINZ, help="made by musicbrainz.py, to find what mb means")
    args = parser.parse_args()
    if args.partial and args.yes:
        parser.error("finish it before importing it")
    if not args.library.exists():
        sys.exit(f"no library at {args.library}: make one with python3 prototype/vocabulary.py {args.library}")
    lines = (args.songs or args.batch.with_suffix(".songs.jsonl")).read_text().splitlines()
    songs = {song["song"]: song for song in map(json.loads, lines[:args.up_to])}

    db = sqlite3.connect(args.library if args.yes else ":memory:")
    if not args.yes:  # try it on a copy
        with sqlite3.connect(f"file:{args.library}?mode=ro", uri=True) as library:
            library.backup(db)
    db.execute("PRAGMA foreign_keys = ON")
    batch, places = Batch(db, songs, args.media.expanduser(), args.partial), {}
    musicbrainz = MusicBrainz(args.musicbrainz) if args.musicbrainz.exists() else None
    if args.batch.suffix != ".json":
        files = sorted(args.batch.glob("*.yaml")) if args.batch.is_dir() else [args.batch]
        spec, problems, places = batch_yaml.to_spec({f.name: f.read_text() for f in files}, list(songs.values()), set(batch.tags), musicbrainz, args.partial, args.from_page)
        batch.found += problems
    else:
        try:
            spec = json.loads(args.batch.read_text())
        except json.JSONDecodeError as e:
            sys.exit(f"error    {args.batch} is not JSON: {e}")
    if not any(d[0] == "error" for d in batch.found):
        batch.run(spec)
        if musicbrainz:
            batch.name_people(musicbrainz.people)
    old = batch_yaml.before({f.name: f.read_text() for f in files}, args.from_page) if args.from_page else None
    batch.found = batch_yaml.group(batch.found, places, old) if places else batch.found
    if args.show:
        print(*batch.lines, "", sep="\n")
    for severity, at, message in sorted(batch.found, key=lambda d: d[0]):
        print(f"{severity:8} {at}: {message}")
    errors = sum(d[0] == "error" for d in batch.found)
    if batch.new_tags:
        print("new tags:", len(batch.new_tags) if args.from_page else ", ".join(map(spell, batch.new_tags)))
    print(", ".join(f"{n} {what}" for what, n in batch.count.items()) or "nothing")
    print(f"{errors} errors, {len(batch.found) - errors} warnings.", end=" ")
    if errors or not args.yes:
        db.rollback()
        print("Not imported." if args.yes else "This was a dry run." + (" Fix the errors before importing." if errors else " Import it with --yes."))
    else:
        db.commit()
        print(f"Imported into {args.library}.")
    sys.exit(bool(errors))


if __name__ == "__main__":
    main()
