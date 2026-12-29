"""Batches as an agent writes them: YAML, with W1, W2 for works and R1, R2 for recordings.

METADATA_GUIDE.md explains the format. to_spec() turns one into what import_batch.py takes. It works out
all that follows from the rest: which tags are new, sort names, and what to call a recording without a name.
"""
import json, re
from collections import Counter
from os.path import commonprefix

import yaml

from mbids import plain
from vocabulary import titled

WORK = {"name", "composer", "arranger", "librettist", "composed", "nickname", "opus_no", "catalog_no", "mb",
        "type", "genre", "period", "key", "instruments", "tags", "notes", "parts"}
PLAYED = {"recorded", "conductor", "soloists", "vocalists", "performers", "variant", "genre", "tags", "notes"}
ALBUM = {"name", "mb", "album_artist", "released"}    # about an album as a thing
REC, TRACK = PLAYED | ALBUM | {"tracks"}, PLAYED | {"plays"}
MISSING = re.compile(r"M\d+")          # a track that we don't have
ASKED = {"composer": "who wrote the music", "librettist": "who wrote the words", "composed": "the year it was finished"}
SAID = ("album", "artist", "album_artist", "composer", "year", "genre", "comments")
UNKNOWN, NONE = "unknown", "none"
REMEMBERED = "AI suggestion, may be inaccurate"      # the note on a year that no source has
GROUP = re.compile(r"^The |\b(orchest\w+|philharmoni\w+|symphony|choir|chorus|quartet|quintet|sextet|octet|trio|ensemble|band|singers|players)\b", re.I)
TOP = {"about", "shared", "groups", "works", "recordings", "skipped"}


class Loader(yaml.BaseLoader):
    """Every value is text, so 1953-08 is no date and No is no boolean. A key can't be there twice."""


def mapping(loader, node, deep=False):
    """`<<: *name` puts in the fields of something anchored as &name. What is written out goes before it."""
    pairs = [(loader.construct_object(k, deep=True), loader.construct_object(v, deep=True)) for k, v in node.value]
    if twice := [str(k) for k, n in Counter(k for k, _ in pairs).items() if n > 1]:
        raise yaml.constructor.ConstructorError(None, None, f"{', '.join(twice)} is there twice", node.start_mark)
    out = {}
    for k, v in pairs:
        if k == "<<":
            for other in reversed(v if isinstance(v, list) else [v]):
                if not isinstance(other, dict):
                    raise yaml.constructor.ConstructorError(None, None, "<< takes something with fields", node.start_mark)
                out |= other
    return out | {k: v for k, v in pairs if k != "<<"}


Loader.add_constructor(yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, mapping)


def many(v):
    return [] if v in (None, "", NONE, UNKNOWN) else v if isinstance(v, list) else [v]


def remembered(work):
    """Whether its year is only what the agent remembers."""
    notes = work.get("notes")
    return REMEMBERED in str((notes.get("composed") if isinstance(notes, dict) else notes) or "")


def year(date):
    return int(str(date)[:4]) if re.match(r"\d{4}", str(date)) else None


def order(id):
    return [int(n) for n in re.findall(r"\d+", id)]


def nodes(recs):
    """(id, fields) of every recording, part and track, if it has fields."""
    for id, thing in recs.items():
        if isinstance(thing, dict):
            yield id, thing
            if isinstance(thing.get("tracks"), dict):
                yield from nodes(thing["tracks"])


def go_on(rec, more):
    """A recording with the tracks that a later file adds to it, or None if that says anything else."""
    if not (isinstance(rec, dict) and isinstance(more, dict) and set(more) == {"tracks"} and isinstance(more["tracks"], dict)):
        return None
    tracks = dict(rec["tracks"]) if isinstance(rec.get("tracks"), dict) else {}
    for id, thing in more["tracks"].items():
        tracks[id] = go_on(tracks[id], thing) if id in tracks else thing
        if tracks[id] is None:
            return None
    return {**rec, "tracks": tracks}


def read(texts):
    """{file: YAML} as one document. Numbers count through all the files, so W1 is in one of them. Only the
    tracks of a recording can go on in the next."""
    doc, found = {}, []
    for name, text in texts.items():
        try:
            page = yaml.load(text, Loader) or {}
        except yaml.YAMLError as e:
            found.append(("error", name, f"not YAML: {e}"))
            continue
        if not isinstance(page, dict) or set(page) - TOP:
            found.append(("error", name, f"has only these at the top: {', '.join(sorted(TOP))}"))
            continue
        for section, things in page.items():
            if section == "groups":
                doc["groups"] = doc.get("groups", []) + many(things)
                continue
            if section in ("about", "shared") or not isinstance(things, dict):
                doc.setdefault(section, things)
                continue
            for id, thing in things.items():
                if id in doc.setdefault(section, {}):
                    if section == "recordings" and (whole := go_on(doc[section][id], thing)):
                        doc[section][id] = whole
                        continue
                    found.append(("error", name, f"{id} is in another file already. Numbers go on from one file to the next"
                                  + (". To go on with a recording, write only its `tracks`" if section == "recordings" else "")))
                doc[section][id] = thing
    return doc, found


def to_spec(texts, songs, library_tags, musicbrainz=None, partial=False, since=None):
    """texts: YAML, or {file: YAML}. songs: the batch's songs, S1 first. library_tags: {(kind, name)}.
    partial: more is still to come, so it is no error that songs are missing.
    musicbrainz: a mbids.MusicBrainz, to find what `mb` means.
    since: the first file that is new. What is open in the ones before isn't asked again.
    Returns (spec, problems, places)."""
    problems, places = [], {}
    bad = lambda at, message: problems.append(("error", at, message))
    doc, broken = read(texts if isinstance(texts, dict) else {"the file": texts})
    if broken:
        return None, broken, places
    works, recs = doc.get("works") or {}, doc.get("recordings") or {}
    ids = {f"S{i}": s["song"] for i, s in enumerate(songs, 1)}
    by_song = {f"S{i}": s for i, s in enumerate(songs, 1)}
    titles = {f"S{i}": s["name"] for i, s in enumerate(songs, 1)}
    groups = {" ".join(str(g).split()) for g in doc.get("groups") or ()}
    groups |= {name for kind, name in library_tags if kind == "group"}
    new = {}

    def tag(kind, name, note=None, key="tag"):
        name = " ".join(str(name).split())
        if kind == "person" and name in groups:
            kind = "group"
        if kind is None and ":" in name and name.split(":")[0] in ("type", "genre", "period", "key", "instrument", "variant"):
            kind, name = (x.strip() for x in name.split(":", 1))
        if name and kind not in ("person", "group"):
            name = titled(name)
        if kind is None and ("variant", name) in library_tags:
            kind = "variant"
        if (kind, name) not in library_tags and (kind, name) not in new:
            new[kind, name] = {"kind": kind, "name": name} if kind else {"name": name}
            if kind not in ("person", "group"):
                near = ", ".join(sorted(n for k, n in library_tags if k == kind))
                problems.append(("warning", f"{kind or 'tag'} {name}", f"is new. Is it worth browsing by, or is it one of these? {near}"))
            if kind == "person" and GROUP.search(name):
                problems.append(("warning", f"person {name}", "sounds like a group. If it is one, add it to `groups`, at the top of the page"))
            if kind == "person" and " " in name:
                first, last = name.rsplit(" ", 1)
                new[kind, name]["sort_name"] = f"{last}, {first}"
        ref = f"{kind}:{name}" if kind else name
        return {key: ref, "note": note} if note else ref

    def fields(at, thing, allowed):
        if not isinstance(thing, dict):
            bad(at, "should have fields, such as name")
            return {}, {}
        for extra in set(thing) - allowed:
            bad(at, f"has no field {extra}. There are: {', '.join(sorted(allowed))}")
        notes = thing.get("notes") or {}
        for about in set(notes) - allowed if isinstance(notes, dict) else ():
            bad(at, f"has a note about {about}, which isn't a field. Quote a note that has a comma in it: {{recorded: \"Originally 1997, corrected to 1953 on import\"}}")
        return thing, notes if isinstance(notes, dict) else {"": notes}

    def common(at_, out, thing, notes, attrs, tags):
        for name in attrs:
            values = many(thing.get(name))
            if name in ("composer", "librettist") and "traditional" in values:
                values = [v for v in values if v != "traditional"]
                if name == "composer":
                    tags = tags | {"traditional": None}
                    thing = thing | {"traditional": "traditional"}
            if name in ("composer", "arranger", "librettist", "conductor", "album_artist"):
                for v in values if name != "album_artist" else ():
                    if re.search(r", (?!Jr|Sr)|&|;|/| and ", str(v)):
                        bad(at_, f"{name}: \"{v}\" looks like several people. Write [One Person, Another Person]")
                values = [tag("person", v, notes.get(name), "value") for v in values]
            elif notes.get(name):
                values = [{"value": v, "note": notes[name]} for v in values]
            if values:
                out.setdefault("attrs", {})[name] = values[0] if len(values) == 1 else values
        said = [tag(kind, v, notes.get(name)) for name, kind in tags.items() for v in many(thing.get(name))]
        rest = " ".join(v for k, v in notes.items() if k not in attrs and k not in tags and isinstance(v, str))
        out.setdefault("tags", []).extend(said)
        if rest:
            out["notes"] = rest

    def identify(at, out, thing, kind, who, attr="mbid"):
        """mb is an entry's number in MusicBrainz. Store its MBID, after a look at whether it is the same thing."""
        number = thing.get("mb")
        if number in (None, "", NONE, UNKNOWN):
            return
        if not str(number).isdigit():
            return bad(at, f"mb is the number of an entry in MusicBrainz, not {number}")
        if not musicbrainz:
            return problems.append(("warning", at, "has an mb, but there is no MusicBrainz to find it in, so it is left out"))
        if not (found := musicbrainz.entry(kind, int(number))):
            return bad(at, f"there is no {kind} {number} in MusicBrainz")
        gid, names, credited = found
        ours, theirs = plain(out["name"]), [plain(n) for n in names]
        if not any(ours in n or n in ours for n in theirs if n):
            problems.append(("warning", at, f"is {out['name']}, but mb {number} is {names[0]}. Are they the same?"))
        elif kind == "work" and many(who) and credited and not {plain(str(w)) for w in many(who)} & credited:
            problems.append(("warning", at, f"{out['name']} is by {', '.join(map(str, many(who)))}, but mb {number} is a {names[0]} by someone else"))
        out.setdefault("attrs", {})[attr] = gid
        ours = {plain(str(w)) for w in many(who)}
        for relation, name, composers, called in musicbrainz.originals(int(number)) if kind == "work" and ours and thing.get("period") else ():  # a jazz tune on another's chords is no arrangement
            if composers and not ours & called:
                original = ", ".join(composers)
                problems.append(("warning", at, f"MusicBrainz says {out['name']} is {relation}{'' if relation == 'based on' else ' of'} {name}, by {original}, who isn't its composer here. "
                    f"If it is an arrangement, the composer is {original}, and {', '.join(map(str, many(who)))} the arranger. If it is a new piece on their themes, leave it"))
                break

    def work(at, thing):
        thing, notes = fields(at, {"name": thing} if isinstance(thing, str) else thing, WORK)
        out = {"name": thing.get("name") or at}
        common(at, out, thing, notes, ("composer", "arranger", "librettist", "composed", "nickname", "opus_no", "catalog_no"),
               {"type": "type", "genre": "genre", "period": "period", "key": "key", "instruments": "instrument", "tags": None})
        identify(at, out, thing, "work", thing.get("composer"))
        confirm(at, out["name"], thing)
        return out

    file_years = {}     # of each work: the years on the files that play it
    def collect(tracks):
        for key, t in tracks.items():
            t = t if isinstance(t, dict) else {"plays": t}
            if isinstance(t.get("tracks"), dict):
                collect(t["tracks"])
            for played in many(t.get("plays")) if key in by_song else ():
                file_years.setdefault(str(played).split(".")[0], set()).add(year(by_song[key].get("year")))
    collect(recs)

    def confirm(at, name, thing):
        """Is `composed` in MusicBrainz, or in a file? If not, a note has to say where it is from."""
        when, number = year(thing.get("composed")), str(thing.get("mb") or "")
        if not musicbrainz:
            return
        if not number.isdigit() and (alike := musicbrainz.called(name, many(thing.get("composer")))):
            problems.append(("warning", at, f"{name} has no entry in MusicBrainz, but it has " + "; ".join(f"mb {id}: {title}" + (f" [{comment}]" if comment else "") for id, title, comment in alike) + ". Is it one of those?"))
        if not when and number.isdigit() and not (thing.get("notes") if not isinstance(thing.get("notes"), dict) else thing["notes"].get("composed")):
            written, released = musicbrainz.years(int(number))
            if written or released and not thing.get("period"):
                bad(at, f"{name} has no `composed`, but MusicBrainz says " + (f"it was written in {min(written)}" + (f"-{max(written)}" if len(written) > 1 else "") if written else f"that a recording first came out in {released}")
                    + f". Give that, or if it can't be right, leave `{UNKNOWN}` with a note `composed` that says why")
        if not when or number == UNKNOWN:
            return
        written, released = musicbrainz.years(int(number)) if number.isdigit() else (set(), None)
        notes = thing.get("notes")
        said = notes.get("composed") if isinstance(notes, dict) else notes
        if said or when in written or when == released and not thing.get("period") or when in file_years.get(at.split(".")[0], ()):
            return
        has = "only has the year that a recording came out" if when == released else f"has {', '.join(map(str, sorted(written)))}" if written else f"has only a first release in {released}" if released else "doesn't say when"
        bad(at, f"{name} was composed in {when}, but MusicBrainz {has}, and no file says it. Give the note `composed: \"{REMEMBERED}\"`, or if another entry has {when}, a note that says which")

    def look_at_dates(id, name, thing):
        """The date of a reissue, given as that of a recording, is long after the rest of the album."""
        whens = {}
        def walk(tracks, above):
            for key, t in tracks.items():
                t = t if isinstance(t, dict) else {}
                when = t.get("recorded") or above
                if isinstance(t.get("tracks"), dict):
                    walk(t["tracks"], when)
                elif year(when):
                    whens[key] = year(when)
        walk(thing["tracks"], thing.get("recorded"))
        if (out := year(thing.get("released"))) and (after := [k for k, y in whens.items() if y > out]):
            problems.append(("warning", id, f"{name} came out in {out}, but {', '.join(after)} were recorded later"))
        years = sorted(whens.values())
        gap, late = max(((b - a, b) for a, b in zip(years, years[1:])), default=(0, 0))
        if gap >= 15 and sum(y >= late for y in years) * 2 < len(years):
            tracks = ", ".join(f"{k} ({y})" for k, y in whens.items() if y >= late)
            problems.append(("warning", id, f"{tracks}: recorded {gap} years or more after the rest of {name}. Is that when a reissue came out? If nothing has the real date, it is `{UNKNOWN}`"))

    spec = {"v": 1, "about": " ".join(str(doc.get("about") or "A batch.").split()), "works": [], "recs": []}
    paths = {}
    for id, thing in works.items():
        if not re.fullmatch(r"W\d+", id):
            bad(id, "a work is W1, W2 and so on")
            continue
        out = work(id, thing)
        out["ref"] = id.lower()
        places[f"works[{len(spec['works'])}]"] = id
        spec["works"].append(out)
        paths[id], tree = id.lower(), {id: out}
        if not isinstance(thing, dict):
            continue
        for field, question in ASKED.items():
            if not thing.get(field):
                bad(id, f"{thing.get('name')} doesn't say {question}. Give `{field}`: an answer, `{UNKNOWN}`"
                        + (f", or `{NONE}` if it has no words" if field == "librettist" else ""))
        if musicbrainz and not thing.get("mb"):
            bad(id, f"{thing.get('name')} doesn't say which MusicBrainz entry it is. Give `mb`: its number, or `{NONE}` if there is no entry")
        parts = thing.get("parts") or {}
        if not isinstance(parts, dict):
            bad(id, f"parts are numbered: {id}.1, {id}.2, and {id}.1.1 for a part of {id}.1")
            continue
        for part in sorted(parts, key=order):
            above, _, n = part.rpartition(".")
            if above not in tree or not n.isdigit():
                bad(part, f"is not a part of anything in {id}")
                continue
            siblings = tree[above].setdefault("parts", [])
            if int(n) != len(siblings) + 1:
                bad(part, f"comes after {above}.{len(siblings)}, so it should be {above}.{len(siblings) + 1}" if siblings else f"should be {above}.1")
            tree[part] = work(part, parts[part])
            siblings.append(tree[part])
            paths[part] = f"{paths[above]}/{len(siblings)}"

    names = {}      # of every work and part, by id
    for id, thing in works.items():
        parts = thing.get("parts") if isinstance(thing, dict) else None
        for i, c in {id: thing, **(parts if isinstance(parts, dict) else {})}.items():
            names[i] = str(c.get("name") or i) if isinstance(c, dict) else str(c)
    absent, used, played, album = Counter(), Counter(), {}, {}      # played: {(what it's in, work): [(when, singers) of each track]}

    def title(played):
        """What a recording without a name is called: the works in it, or the one part of a work."""
        whole = {}
        for c in played:
            whole.setdefault(c.split(".")[0], []).append(c)
        if not 0 < len(whole) <= 3:
            return None
        out = []
        for root, parts in whole.items():
            part = ".".join(commonprefix([p.split(".") for p in parts]))
            out.append(names[root] if part == root else f"{names[root]}: {names[part]}")
        return " / ".join(out)

    def performers(at, out, thing, notes, attrs):
        common(at, out, thing, notes, ("conductor", "recorded", *attrs), {"genre": "genre", "variant": "variant", "tags": None})
        for name in ("soloists", "vocalists", "performers"):
            who = {} if thing.get(name) in (None, UNKNOWN, NONE) else thing[name]
            who = who if isinstance(who, dict) else {w: None for w in many(who)}
            if who:
                out.setdefault("attrs", {})[name[:-1]] = [tag("person", w, role or None, "value") for w, role in who.items()]

    def track(s, thing, inside, above, extra=()):
        """above: what holds for all that it is in."""
        thing, notes = fields(s, thing if isinstance(thing, dict) else {"plays": thing}, TRACK | set(extra))
        used[s] += 1
        out, whole = {"song": ids[s], "plays": []}, []
        performers(s, out, thing, notes, ("album_artist", "released") if extra else ())
        for c in many(thing.get("plays")):
            if c not in paths:
                bad(s, f"plays {c}, which isn't in works")
            else:
                out["plays"].append(paths[c])
                whole.append(c)
        if found := by_song[s].get("mb_recording"):
            out.setdefault("attrs", {})["mbid"] = found
        facts = above | {k: v for k, v in thing.items() if v not in (None, "")}
        for root in dict.fromkeys(c.split(".")[0] for c in whole):
            played.setdefault((inside, root), []).append((facts.get("recorded"), facts.get("vocalists")))
        return out, whole

    def missing(m, thing, known):
        """A track that we don't have. known: whether the album has an entry in MusicBrainz, to know a name from."""
        thing, notes = fields(m, thing if isinstance(thing, dict) else {"plays": thing}, TRACK | {"name"})
        absent[m] += 1
        out, whole = {"missing": True, "plays": []}, []
        performers(m, out, thing, notes, ())
        if name := thing.get("name"):
            out["name"] = name
            if not known:
                bad(m, f"is called {name}, but the album has no `mb` to know that from. Leave the name out, or give the album's `mb`")
        for c in many(thing.get("plays")):
            if c not in paths:
                bad(m, f"plays {c}, which isn't in works")
            else:
                out["plays"].append(paths[c])
                whole.append(c)
        return out, whole

    no_entry = lambda name: f"{name} doesn't say which MusicBrainz release it is. Give `mb`: its number, or `{NONE}` if there is no entry"

    def has_song(tracks):
        return any(k in ids or isinstance(t, dict) and isinstance(t.get("tracks"), dict) and has_song(t["tracks"]) for k, t in tracks.items())

    def rec(id, thing, at, above, top=True):
        """Returns (it as import_batch.py takes it, the works it plays)."""
        places[at] = id
        thing, notes = fields(id, thing, REC)
        tracks = thing.get("tracks") or {}
        if not isinstance(tracks, dict) or not tracks:
            bad(id, "`tracks` says what each song plays, such as `S1: W1.2`")
            return None, []
        if top and not has_song(tracks):
            bad(id, "has none of our songs")
            return None, []
        (first, only), *others = tracks.items()
        single = "Single" in map(titled, map(str, many(thing.get("tags"))))
        if top and not others and first in ids and (single or not ALBUM & set(thing)):    # a song that belongs to nothing is a track by itself
            only = only if isinstance(only, dict) else {"plays": only}
            if not set(only) & set(thing):
                out, whole = track(first, {k: v for k, v in thing.items() if k != "tracks"} | only, id, {}, ALBUM)
                out["name"] = thing.get("name") or title(whole) or titles[first]
                if single:
                    if thing.get("name"):
                        album[first] = id
                    if musicbrainz and not thing.get("mb"):
                        bad(id, no_entry(out["name"]))
                    identify(id, out, thing, "release", None, "mb_release")
                return out, whole
        out, whole = {"parts": []}, []
        performers(id, out, thing, notes, ("album_artist", "released"))
        facts, parts = above | {k: v for k, v in thing.items() if v not in (None, "")}, 0
        for key, inner in tracks.items():
            inside = f"{at}.parts[{len(out['parts'])}]"
            if key in ids:
                if top and thing.get("name"):
                    album[key] = id
                places[inside] = key
                made, plays = track(key, inner, id, facts)
            elif MISSING.fullmatch(key):
                places[inside] = key
                made, plays = missing(key, inner, str(facts.get("mb") or "").isdigit())
            elif re.fullmatch(re.escape(id) + r"\.\d+", key):
                parts += 1
                if key != f"{id}.{parts}":
                    bad(key, f"should be {id}.{parts}")
                made, plays = rec(key, inner, inside, facts, False)
            else:
                bad(id, f"there is no song {key}" if key.startswith("S") else f"has {key} in its tracks. A song is S1, a part of {id} is {id}.1, and a track that we don't have is M1")
                continue
            whole += plays
            if made:
                out["parts"].append(made)
        name = thing.get("name") or (title(whole) if top or thing.get("mb") else None)
        if name:
            out["name"] = name
        elif top:
            bad(id, "needs a name, such as that of the album")
            return None, whole
        if top and musicbrainz and thing.get("name") and not thing.get("mb"):
            bad(id, no_entry(name))
        if top and thing.get("name"):
            if not thing.get("released"):
                problems.append(("warning", id, f"{name} doesn't say when it came out. Give `released`: a date, or `{UNKNOWN}`"))
            look_at_dates(id, name, thing)
            if thing.get("album_artist") and len(genres := {titled(str(g)) for _, t in nodes({id: thing}) for g in many(t.get("genre"))}) > 1:
                problems.append(("warning", id, f"{name} is by one artist, but its tracks are {', '.join(sorted(genres))}. Say one genre, of the whole"))
            if not thing.get("album_artist"):
                problems.append(("warning", id, f"{name} has no album_artist. That says that it is by various artists. Is it?"))
        if name:
            identify(id, out, thing, "release", None)
        return (out if out["parts"] else None), whole

    for id, thing in recs.items():
        if not re.fullmatch(r"R\d+", id):
            bad(id, "a recording is R1, R2 and so on")
            continue
        made, _ = rec(id, thing, f"recs[{len(spec['recs'])}]", {})
        if made:
            spec["recs"].append(made)
    for (inside, root), said in played.items():
        if any(when is None for when, _ in said):
            bad(inside, f"doesn't say when {names[root]} was recorded. Give `recorded`: a date, or `{UNKNOWN}`")

    for s, why in (doc.get("skipped") or {}).items():
        used[s] += 1
        if s in ids:
            spec.setdefault("skip", []).append({"song": ids[s], "why": why})
        else:
            bad("skipped", f"there is no song {s}")
    for s, n in used.items():
        if n > 1:
            bad(s, f"\"{titles[s]}\" is used {n} times. A song is one file, so it is one track")
    for m, n in absent.items():
        if n > 1:
            bad(m, f"is there {n} times. Numbers go on from one album to the next")
    if (left := [s for s in ids if not used[s]]) and not partial:
        bad("the file", f"{len(left)} songs are in no recording: " + ", ".join(f"{s} \"{titles[s]}\"" for s in left[:12]) + (" ..." if len(left) > 12 else ""))
    spec["tags"] = list(new.values())
    asked = [(f, q, [(i, c.get("name"), c.get(f)) for i, c in works.items() if isinstance(c, dict)]) for f, q in ASKED.items()]
    is_a = lambda root: works[root].get("type") if isinstance(works[root], dict) else None
    known = lambda values: next((v for v in values if v not in (None, UNKNOWN)), UNKNOWN)
    asked.append(("recorded", "when these people played it", [(at, names[c], known(w for w, _ in said)) for (at, c), said in played.items()]))
    asked.append(("vocalists", "who sings in it", [(at, names[c], known(str(s) if s else None for _, s in said)) for (at, c), said in played.items() if titled(str(is_a(c))) == "Opera"]))
    on = {}
    for s in used:
        if s in by_song:
            on.setdefault(by_song[s].get("album"), []).append(s in album)
    asked.append(("name", "which album they are on", [("the songs' album", name, any(done) or UNKNOWN) for name, done in on.items() if name and len(done) >= 5]))
    if musicbrainz:
        asked.append(("recordings' mb", "which MusicBrainz release they are", [(i, r["name"], r.get("mb") or UNKNOWN) for i, r in recs.items() if isinstance(r, dict) and r.get("name")]))
        asked.append(("mb", "which MusicBrainz entry they are", [(i, c.get("name"), c.get("mb") or UNKNOWN) for i, c in works.items() if isinstance(c, dict)]))
    old, _ = before(texts, since) if since else (set(), "")
    for field, question, rows in asked:
        rows = [r for r in rows if r[0] not in old and not (since and r[0] == "the songs' album")]
        if open_ := [f"{i} {name}" for i, name, v in rows if v == UNKNOWN]:
            problems.append(("open", field, f"{len(rows) - len(open_)} of {len(rows)} say {question}. Still to find out: {', '.join(open_)}"))
    return spec, problems, places


def before(texts, since):
    """({ids that are only in the files before this one}, all that those say)"""
    ids = lambda text: set(re.findall(r"\b[WRSM]\d+(?:\.\d+)*\b(?=:)", text))
    old = {name: text for name, text in texts.items() if name < since}
    new = set().union(*(ids(text) for name, text in texts.items() if name >= since))
    return set().union(*map(ids, old.values())) - new, "\n".join(old.values())


def group(found, places, old=None):
    """Say each thing once, with everything it is true of: ("warning", "W1, W4", "has no type"). old: what before() gave, to leave out what is odd there."""
    out = {}
    for severity, at, message in found:
        if head := re.match(r"(?:works|recs)\[\d+\](?:\.parts\[\d+\])*", at):
            known = head[0]
            while known not in places and ".parts" in known:
                known = known.rpartition(".parts")[0]
            at = places.get(known, known) + at[len(known):].replace(".attrs", "").replace(".parts", " part")
        if old and severity == "warning":
            names = re.findall(r"\b(?:person|group):(.+?)(?= is a lot like|, also new|\. Are|$)", message)
            if at.split()[0].rstrip(":,") in old[0] or names and all(n in old[1] for n in names):
                continue
        same = re.sub(r"^.*? (?=(has no|is classical, but) )", "", message)
        out.setdefault((severity, same), []).append(at)
    return [(s, ", ".join(ats[:15]) + (f" and {len(ats) - 15} more" if len(ats) > 15 else ""), m) for (s, m), ats in out.items()]


def gaps(songs):
    """{number of a song: the numbers skipped right before it}, on an album of which we have most. rest counts as ours."""
    have = {(s.get("disc", 1), s.get("track")) for _, s in songs} | {(d, t) for d, t, _ in songs[0][1].get("rest", ())}
    if any(t is None for _, t in have):
        return {}
    out = {}
    for disc in {d for d, _ in have}:
        ours = {t for d, t in have if d == disc}
        if len(ours) * 2 < max(ours):
            continue
        for n in sorted(set(range(1, max(ours))) - ours):
            after = min(((s["track"], id) for id, s in songs if s.get("disc", 1) == disc and s["track"] > n), default=None)
            if after:
                out.setdefault(after[1], []).append(n)
    return out


def pages(songs, size=30):
    """The songs for an agent to read, by album, on pages of about this many. What is the same for a whole
    album is said once. A long album goes on over several pages, and says it again on each."""
    albums, out, on = {}, [""], 0
    for i, s in enumerate(songs, 1):
        albums.setdefault((s.get("album"), s.get("path", "").rsplit("/", 1)[0]), []).append((f"S{i}", s))
    for (album, _), all_rows in albums.items():
        shared = {k: all_rows[0][1].get(k) for k in SAID if len({r.get(k) for _, r in all_rows}) == 1 and all_rows[0][1].get(k) is not None}
        skipped, rest = gaps(all_rows), all_rows[0][1].get("rest", ())
        for start in range(0, len(all_rows), size):
            rows = all_rows[start:start + size]
            if on and on + len(rows) > size:
                out.append("")
                on = 0
            on += len(rows)
            lines = [f"ALBUM {album or '(none)'}" + (" (continued)" if start else "")]
            lines += [f"  {'file tag ' if k in ('year', 'genre', 'comments') else 'album credit, '}{k}: {v}" for k, v in shared.items() if k != "album"]
            if rest:
                lines.append(f"  the library also has these {len(rest)} songs of this album. They aren't missing, and not yours to describe: " + "; ".join(name for *_, name in rest))
            for id, s in rows:
                if id in skipped:
                    lines.append(f"  (track {', '.join(map(str, skipped[id]))} of the album isn't in the library)")
                own = "; ".join(f"{k}: {s[k]}" for k in SAID if k != "album" and k not in shared and s.get(k) is not None)
                m = round(s.get("ms", 0) / 1000)
                lines.append(f"  {id}  {s['name']}  ({m // 60}:{m % 60:02})" + (f"  [{own}]" if own else ""))
            out[-1] += "\n".join(lines) + "\n\n"
    return [p.rstrip("\n") + "\n" for p in out]
