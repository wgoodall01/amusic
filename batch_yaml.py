"""Batches as an agent writes them: YAML, with C1, C2 for compositions and R1, R2 for recordings.

importing.md explains the format. to_spec() turns one into what import_batch.py takes. It works out
all that follows from the rest: which tags are new, sort names, and what to call a recording.
"""
import json, re
from collections import Counter

import yaml

from mbids import plain

COMP = {"name", "composer", "arranger", "lyricist", "composed", "nickname", "opus_no", "catalog_no", "mb",
        "type", "genre", "period", "key", "instruments", "tags", "notes", "parts"}
REC = {"of", "recorded", "conductor", "soloists", "groups", "artists", "genre", "tags", "notes", "tracks"}
ALBUM = {"name", "mb", "artist", "released", "tags", "notes", "recordings"}
ASKED = {"composer": "who wrote the music", "lyricist": "who wrote the words", "composed": "the year it was finished"}
SAID = ("album", "artist", "album_artist", "composer", "year", "genre", "comments")
UNKNOWN, NONE = "unknown", "none"
TOP = {"about", "shared", "compositions", "recordings", "albums", "skipped"}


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


def order(id):
    return [int(n) for n in re.findall(r"\d+", id)]


def read(texts):
    """{file: YAML} as one document. Numbers count through all the files, so C1 is in one of them."""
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
            if section in ("about", "shared") or not isinstance(things, dict):
                doc.setdefault(section, things)
                continue
            for id, thing in things.items():
                if id in doc.setdefault(section, {}):
                    found.append(("error", name, f"{id} is in another file already. Numbers go on from one file to the next"))
                doc[section][id] = thing
    return doc, found


def to_spec(texts, songs, library_tags, musicbrainz=None, partial=False):
    """texts: YAML, or {file: YAML}. songs: the batch's songs, S1 first. library_tags: {(kind, name)}.
    partial: more is still to come, so it is no error that songs are missing.
    musicbrainz: a mbids.MusicBrainz, to find what `mb` means.
    Returns (spec, problems, places)."""
    problems, places = [], {}
    bad = lambda at, message: problems.append(("error", at, message))
    doc, broken = read(texts if isinstance(texts, dict) else {"the file": texts})
    if broken:
        return None, broken, places
    comps, recs = doc.get("compositions") or {}, doc.get("recordings") or {}
    ids = {f"S{i}": s["song"] for i, s in enumerate(songs, 1)}
    by_song = {f"S{i}": s for i, s in enumerate(songs, 1)}
    titles = {f"S{i}": s["name"] for i, s in enumerate(songs, 1)}
    groups = {str(g) for r in recs.values() if isinstance(r, dict) for g in many(r.get("groups"))}
    groups |= {name for kind, name in library_tags if kind == "group"}
    new = {}

    def tag(kind, name, note=None, key="tag"):
        name = " ".join(str(name).split())
        if kind == "person" and name in groups:
            kind = "group"
        if kind is None and ":" in name and name.split(":")[0] in ("type", "genre", "period", "key", "instrument"):
            kind, name = (x.strip() for x in name.split(":", 1))
        if (kind, name) not in library_tags and (kind, name) not in new:
            new[kind, name] = {"kind": kind, "name": name} if kind else {"name": name}
            if kind not in ("person", "group"):
                near = ", ".join(sorted(n for k, n in library_tags if k == kind))
                problems.append(("warning", f"{kind or 'tag'} {name}", f"is new. Is it worth browsing by, or is it one of these? {near}"))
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
            if name in ("composer", "lyricist") and "traditional" in values:
                values = [v for v in values if v != "traditional"]
                if name == "composer":
                    tags = tags | {"traditional": None}
                    thing = thing | {"traditional": "traditional"}
            if name in ("composer", "arranger", "lyricist", "conductor", "artist"):
                for v in values if name != "artist" else ():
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

    def identify(at, out, thing, kind, who):
        """mb is an entry's number in the lookup. Store its MBID, after a look at whether it is the same thing."""
        number = thing.get("mb")
        if number in (None, "", NONE, UNKNOWN):
            return
        if not str(number).isdigit():
            return bad(at, f"mb is the number after `mb` in a lookup, not {number}")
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
        out.setdefault("attrs", {})["mbid"] = gid

    def comp(at, thing):
        thing, notes = fields(at, {"name": thing} if isinstance(thing, str) else thing, COMP)
        out = {"name": thing.get("name") or at}
        common(at, out, thing, notes, ("composer", "arranger", "lyricist", "composed", "nickname", "opus_no", "catalog_no"),
               {"type": "type", "genre": "genre", "period": "period", "key": "key", "instruments": "instrument", "tags": None})
        identify(at, out, thing, "work", thing.get("composer"))
        return out

    spec = {"v": 1, "about": " ".join(str(doc.get("about") or "A batch.").split()), "comps": [], "recs": []}
    paths = {}
    for id, thing in comps.items():
        if not re.fullmatch(r"C\d+", id):
            bad(id, "a composition is C1, C2 and so on")
            continue
        out = comp(id, thing)
        out["ref"] = id.lower()
        places[f"comps[{len(spec['comps'])}]"] = id
        spec["comps"].append(out)
        paths[id], nodes = id.lower(), {id: out}
        if not isinstance(thing, dict):
            continue
        for field, question in ASKED.items():
            if not thing.get(field):
                bad(id, f"{thing.get('name')} doesn't say {question}. Give `{field}`: an answer, `{UNKNOWN}`"
                        + (f", or `{NONE}` if it has no words" if field == "lyricist" else ""))
        if musicbrainz and not thing.get("mb"):
            bad(id, f"{thing.get('name')} doesn't say which MusicBrainz entry it is. Give `mb`: the number from a lookup, or `{NONE}` if there is no entry")
        parts = thing.get("parts") or {}
        if not isinstance(parts, dict):
            bad(id, f"parts are numbered: {id}.1, {id}.2, and {id}.1.1 for a part of {id}.1")
            continue
        for part in sorted(parts, key=order):
            above, _, n = part.rpartition(".")
            if above not in nodes or not n.isdigit():
                bad(part, f"is not a part of anything in {id}")
                continue
            siblings = nodes[above].setdefault("parts", [])
            if int(n) != len(siblings) + 1:
                bad(part, f"comes after {above}.{len(siblings)}, so it should be {above}.{len(siblings) + 1}" if siblings else f"should be {above}.1")
            nodes[part] = comp(part, parts[part])
            siblings.append(nodes[part])
            paths[part] = f"{paths[above]}/{len(siblings)}"

    refs, used = {}, Counter()
    for id, thing in recs.items():
        thing, notes = fields(id, thing, REC)
        if not thing:
            continue
        out = {"ref": id.lower()}
        of = str(thing.get("of") or "")
        if of not in comps:
            bad(id, f"`of` is the composition it performs, such as C1, not {of or 'nothing'}")
        if not thing.get("recorded"):
            bad(id, f"doesn't say when it was recorded. Give `recorded`: a date, or `{UNKNOWN}`")
        common(id, out, thing, notes, ("conductor", "recorded"), {"genre": "genre", "groups": "group", "artists": "person", "tags": None})
        soloists = {} if thing.get("soloists") in (None, UNKNOWN, NONE) else thing["soloists"]
        soloists = soloists if isinstance(soloists, dict) else {s: None for s in many(soloists)}
        if soloists:
            out.setdefault("attrs", {})["soloist"] = [tag("person", s, role or None, "value") for s, role in soloists.items()]
        kind = (comps.get(of) or {}).get("type") if isinstance(comps.get(of), dict) else None
        if kind == "opera":
            for s, role in soloists.items():
                if not role:
                    bad(id, f"{s} is in the cast, but as whom? Write it as `{s}: role`")
        who = many(thing.get("conductor")) or list(soloists) or many(thing.get("artists")) or many(thing.get("groups"))
        when = many(thing.get("recorded"))
        out["name"] = ", ".join([" & ".join(map(str, who[:2])) or "Unknown"] + when[:1])
        out["tracks"] = []
        tracks = thing.get("tracks") or {}
        if not isinstance(tracks, dict) or not tracks:
            bad(id, "`tracks` says which part each song plays, such as `S1: C1.2`")
            continue
        for s, plays in tracks.items():
            if s not in ids:
                bad(id, f"there is no song {s}")
                continue
            used[s] += 1
            refs_ = []
            for c in many(plays):
                if c not in paths:
                    bad(id, f"{s} plays {c}, which isn't in compositions")
                else:
                    refs_.append(paths[c])
                    if c.split(".")[0] != of:
                        bad(id, f"{s} plays {c}, but {id} is a recording of {of}. Another composition is another recording")
            track = {"song": ids[s], "plays": refs_}
            if found := by_song[s].get("mb_recording"):
                track["attrs"] = {"mbid": found}
            out["tracks"].append(track)
        places[f"recs[{len(spec['recs'])}]"] = id
        refs[id] = out["ref"]
        spec["recs"].append(out)

    for id, thing in (doc.get("albums") or {}).items():
        thing, notes = fields(id, thing, ALBUM)
        out = {"name": thing.get("name") or id}
        common(id, out, thing, notes, ("artist", "released"), {"tags": None})
        if musicbrainz and not thing.get("mb"):
            bad(id, f"{out['name']} doesn't say which MusicBrainz release it is. Give `mb`: the number from a lookup, or `{NONE}` if there is no entry")
        identify(id, out, thing, "release", None)
        listed = many(thing.get("recordings"))
        for r in listed:
            if r not in refs:
                bad(id, f"there is no recording {r}")
        out["recs"] = [refs[r] for r in listed if r in refs]
        if out["recs"]:
            places[f"releases[{len(spec.get('releases', []))}]"] = id
            spec.setdefault("releases", []).append(out)
    for s, why in (doc.get("skipped") or {}).items():
        used[s] += 1
        if s in ids:
            spec.setdefault("skip", []).append({"song": ids[s], "why": why})
        else:
            bad("skipped", f"there is no song {s}")
    for s, n in used.items():
        if n > 1:
            bad(s, f"\"{titles[s]}\" is used {n} times. A song is one file, so it is in one recording")
    if (missing := [s for s in ids if not used[s]]) and not partial:
        bad("the file", f"{len(missing)} songs are in no recording: " + ", ".join(f"{s} \"{titles[s]}\"" for s in missing[:12]) + (" ..." if len(missing) > 12 else ""))
    spec["tags"] = list(new.values())
    asked = [(f, q, [(i, c.get("name"), c.get(f)) for i, c in comps.items() if isinstance(c, dict)]) for f, q in ASKED.items()]
    asked.append(("recorded", "when these people played it", [(i, (comps.get(r.get("of")) or {}).get("name") if isinstance(comps.get(r.get("of")), dict) else "", r.get("recorded")) for i, r in recs.items() if isinstance(r, dict)]))
    work = lambda r: comps.get(r.get("of")) if isinstance(comps.get(r.get("of")), dict) else {}
    operas = [(i, r) for i, r in recs.items() if isinstance(r, dict) and work(r).get("type") == "opera"]
    asked.append(("soloists", "who sings which role", [(i, work(r).get("name"), r.get("soloists") or UNKNOWN) for i, r in operas]))
    albums = {r: a for a, thing in (doc.get("albums") or {}).items() if isinstance(thing, dict) for r in many(thing.get("recordings"))}
    on = {}
    for i, r in recs.items():
        for s in (r.get("tracks") or {}) if isinstance(r, dict) and isinstance(r.get("tracks"), dict) else ():
            if s in by_song:
                on.setdefault(by_song[s].get("album"), []).append(i in albums)
    asked.append(("albums", "which release they are", [("the songs' album", name, any(done) or UNKNOWN) for name, done in on.items() if name and len(done) >= 5]))
    if musicbrainz:
        asked.append(("albums' mb", "which MusicBrainz entry they are", [(i, a.get("name"), a.get("mb") or UNKNOWN) for i, a in (doc.get("albums") or {}).items() if isinstance(a, dict)]))
        asked.append(("mb", "which MusicBrainz entry they are", [(i, c.get("name"), c.get("mb") or UNKNOWN) for i, c in comps.items() if isinstance(c, dict)]))
    for field, question, rows in asked:
        if open_ := [f"{i} {name}" for i, name, v in rows if v == UNKNOWN]:
            problems.append(("open", field, f"{len(rows) - len(open_)} of {len(rows)} say {question}. Still to find out: {', '.join(open_)}"))
    return spec, problems, places


def group(found, places):
    """Say each thing once, with everything it is true of: ("warning", "C1, C4", "has no type")."""
    out = {}
    for severity, at, message in found:
        head = re.match(r"(?:comps|recs|releases)\[\d+\]", at)
        if head:
            at = places.get(head[0], head[0]) + at[head.end():].replace(".attrs", "").replace(".parts", " part")
        same = re.sub(r"^.*? (?=(has no|is classical, but) )", "", message)
        out.setdefault((severity, same), []).append(at)
    return [(s, ", ".join(ats[:15]) + (f" and {len(ats) - 15} more" if len(ats) > 15 else ""), m) for (s, m), ats in out.items()]


def pages(songs, size=30):
    """The songs for an agent to read, by album, on pages of about this many. What is the same for a whole
    album is said once. A long album goes on over several pages, and says it again on each."""
    albums, out, on = {}, [""], 0
    for i, s in enumerate(songs, 1):
        albums.setdefault((s.get("album"), s.get("path", "").rsplit("/", 1)[0]), []).append((f"S{i}", s))
    for (album, _), all_rows in albums.items():
        shared = {k: all_rows[0][1].get(k) for k in SAID if len({r.get(k) for _, r in all_rows}) == 1 and all_rows[0][1].get(k) is not None}
        for start in range(0, len(all_rows), size):
            rows = all_rows[start:start + size]
            if on and on + len(rows) > size:
                out.append("")
                on = 0
            on += len(rows)
            lines = [f"ALBUM {album or '(none)'}" + (" (continued)" if start else "")]
            lines += [f"  {'file tag ' if k in ('year', 'genre', 'comments') else 'album credit, '}{k}: {v}" for k, v in shared.items() if k != "album"]
            for id, s in rows:
                own = "; ".join(f"{k}: {s[k]}" for k in SAID if k != "album" and k not in shared and s.get(k) is not None)
                m = round(s.get("ms", 0) / 1000)
                lines.append(f"  {id}  {s['name']}  ({m // 60}:{m % 60:02})" + (f"  [{own}]" if own else ""))
            out[-1] += "\n".join(lines) + "\n\n"
    return [p.rstrip("\n") + "\n" for p in out]
