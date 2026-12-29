# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2", "jsonschema", "pyyaml"]
# ///
"""Make one batch of many that were written apart, so that everything in it is there once.

    uv run prototype/merge_batches.py FOLDER OUT        FOLDER is what describe.py filled. Writes OUT.yaml and OUT.songs.jsonl

Two recordings are one album if they have the same MusicBrainz release. Two works are the same if they have the same MusicBrainz entry, or the same name, composer and
arranger. Two names are the same person if MusicBrainz credits one artist with both.

A song comes in many versions, and each may have been written down as a work of its own: "Bass Cannon", and "Bass
Cannon (Zomboy Remix)". So for songs, a title counts without what only names a version. Two songs with one title are the same if
a writer is the same, or if a writer isn't known and somebody performs both.

What it can't tell, it prints: names that are a lot alike, and songs that have the same title. Settle those in
FOLDER/same.yaml, and run it again:

    people: {Arnold Schoenberg: [Arnold Schönberg]}       the name to keep, and those that become it
    works: {02/W5: [07/W1]}                        likewise, by batch and number
    different: [[Bill Evans, Gil Evans], [02/W5, 09/W3]]      not the same, so don't ask again
"""
import itertools, json, re, sys
from collections import Counter
from pathlib import Path

import yaml

import batch_yaml
from batch_yaml import MISSING, NONE, REMEMBERED, UNKNOWN, many, nodes, order, remembered, year
from mbids import DB, MusicBrainz, plain
from vocabulary import titled

PEOPLE = {"works": ("composer", "arranger", "librettist"), "recordings": ("album_artist", "conductor", "soloists", "vocalists", "performers")}
PLAYED = ("recorded", "conductor", "soloists", "vocalists", "performers", "variant", "genre")
number = lambda thing: str(thing["mb"]) if str(thing.get("mb") or "").isdigit() else None


def tidy(rec):
    """A recording with every track a dict, whose `plays` is a list. That goes for the missing ones too."""
    track = lambda v: {**(v if isinstance(v, dict) else {}), "plays": many(v.get("plays") if isinstance(v, dict) else v)}
    return {**rec, "tracks": {k: track(v) if k[0] in "SM" else tidy(v) for k, v in rec["tracks"].items()}}


def load(folder):
    """[(name, songs, document)], with every work, part and track a dict."""
    out = []
    for songs in sorted(folder.glob("*/songs.jsonl")):
        doc, wrong = batch_yaml.read({p.name: p.read_text() for p in sorted((songs.parent / "batch").glob("*.yaml"))})
        if wrong:
            sys.exit(f"{songs.parent.name}: {wrong[0][2]}")
        dicts = lambda things: {k: dict(v) if isinstance(v, dict) else {"name": v} for k, v in (things or {}).items()}
        doc["works"] = dicts(doc.get("works"))
        doc["recordings"] = {k: tidy(r) for k, r in (doc.get("recordings") or {}).items()}
        for c in doc["works"].values():
            c["parts"] = dicts(c.get("parts"))
        out.append((songs.parent.name.split("-")[0], [json.loads(line) for line in songs.read_text().splitlines()], doc))
    return out


# People -----------------------------------------------------------------------

def names_in(thing, field):
    return [str(n) for n in (thing[field] if isinstance(thing.get(field), dict) else many(thing.get(field)))]


def things(doc, section):
    return [thing for _, thing in nodes(doc[section])] if section == "recordings" else doc[section].values()


def everyone(batches):
    count = Counter()
    for _, _, doc in batches:
        for section, fields in PEOPLE.items():
            for thing in things(doc, section):
                count.update(" ".join(n.split()) for f in fields for n in names_in(thing, f))
    return count


def same_people(count, credited, settled):
    """{name: the name to use}. credited: {plain name: MBIDs}. settled: what a person decided. "The" makes no other group."""
    keep, by = {}, {}
    for name in count:
        short = plain(name).removeprefix("the ")
        ids = credited.get(plain(name)) or credited.get(short) or credited.get(f"the {short}") or ()
        by.setdefault(next(iter(ids)) if len(ids) == 1 else short, []).append(name)
    for names in by.values():
        best = max(names, key=lambda n: (count[n], n))
        keep |= {n: best for n in names}
    for best, others in (settled or {}).items():
        become = {keep.get(n, n) for n in (*many(others), best)}
        keep = {k: best if v in become else v for k, v in keep.items()} | {best: best}
    return keep


def rename(batches, keep):
    new = lambda n: keep[" ".join(str(n).split())]
    for _, _, doc in batches:
        for section, fields in PEOPLE.items():
            for thing in things(doc, section):
                for f in fields:
                    v = thing.get(f)
                    if isinstance(v, dict):
                        thing[f] = {new(n): role for n, role in v.items()}
                    elif many(v):
                        thing[f] = list(dict.fromkeys(map(new, many(v))))


# Works -----------------------------------------------------------------

def children(work, id, above):
    depth = above.count(".") + 1
    return [p for p in sorted(work["parts"], key=order) if p.startswith(above + ".") and p.count(".") == depth]


def fill(ours, theirs, at, say):
    """Take over what we don't know, or only remember. Say where the two disagree."""
    guess = remembered(theirs)
    if remembered(ours) and year(theirs.get("composed")) and not guess:
        ours["composed"] = theirs["composed"]
        if isinstance(ours["notes"], dict):
            ours["notes"] = {k: v for k, v in ours["notes"].items() if k != "composed"}
        else:
            ours["notes"] = ours["notes"].replace(REMEMBERED, "").strip()
    elif guess and year(ours.get("composed")):     # ours counts, so theirs brings neither its year nor its note
        notes = theirs["notes"]
        theirs = {k: v for k, v in theirs.items() if k != "composed"} | {"notes": {k: v for k, v in notes.items() if k != "composed"} if isinstance(notes, dict) else None}
    for field, value in theirs.items():
        if field in ("parts", "name", "notes") or value in (None, "", UNKNOWN):
            continue
        if ours.get(field) in (None, "", UNKNOWN) or field == "mb" and ours[field] == NONE:
            ours[field] = value
        elif sorted(map(str, many(ours[field]))) != sorted(map(str, many(value))) and value != NONE:
            say(f"{at} {ours['name']}: {field} is {ours[field]}, and elsewhere {value}")
    if isinstance(theirs.get("notes"), dict) and isinstance(ours.get("notes", {}), dict):
        ours["notes"] = theirs["notes"] | ours.get("notes", {})
    elif theirs.get("notes") and not ours.get("notes"):
        ours["notes"] = theirs["notes"]


VERSION = r"\b(?:re-?mix|mix|edit|version|live|instrumental|acoustic|extended|demo|remaster(?:ed)?|feat|ft|featuring|a cappella|take \d+)\b"


def bare(title):
    """The title of a song without what only names a version of it: Bass Cannon, for Bass Cannon (Zomboy Remix)."""
    out = re.sub(rf"\s*[(\[][^()\[\]]*{VERSION}[^()\[\]]*[)\]]", "", title, flags=re.I)
    out = re.sub(rf"\s+[-–—]\s+[^-–—]*{VERSION}[^-–—]*$|\s+(?:feat|ft)\..*$", "", out, flags=re.I)
    return out.strip() or title


def is_song(work):
    return "Song" in map(titled, map(str, many(work.get("type")))) and not work.get("parts") and not many(work.get("arranger"))


def numbers_differ(a, b):
    """Whether an opus or catalog number tells two works of one name apart: one Sonata is K. 27, and another K. 141."""
    of = lambda work, field: {tuple(re.findall(r"\d+", str(n))) for n in many(work.get(field))} - {()}
    return any(of(a, f) and of(b, f) and not of(a, f) & of(b, f) for f in ("opus_no", "catalog_no"))


def writers(work):
    return {plain(str(n)) for n in many(work.get("composer")) if n != "traditional"}


def performing(doc):
    """{work: who performs it, on any track}, with whoever is said on what a track is in."""
    out = {}

    def walk(recs, above):
        for thing in recs.values():
            who = above | {plain(n) for f in PEOPLE["recordings"] for n in names_in(thing, f)}
            for p in many(thing.get("plays")):
                out.setdefault(p.split(".")[0], set()).update(who)
            walk(thing.get("tracks") or {}, who)

    walk(doc["recordings"], set())
    return out


def join(ours, a, theirs, b, played, say):
    """Fit work b into a. Returns {b's ids: a's ids}. played: the parts of b that songs play."""
    to = {b: a}

    def walk(up_a, up_b):
        have, left = children(ours, a, up_a), children(theirs, b, up_b)
        free, alike = list(have), {}
        for p in left:  # by name first, and what is left over by place, if there are as many
            if hit := next((h for h in free if plain(ours["parts"][h]["name"]) == plain(theirs["parts"][p]["name"])), None):
                alike[p] = hit
                free.remove(hit)
        if len(have) == len(left):
            for p, h in zip(left, have):
                if p not in alike and h in free:
                    alike[p] = h
                    say(f"{a} {ours['name']}: took {theirs['parts'][p]['name']} for {ours['parts'][h]['name']}, by its place")
        for p in left:
            if p not in alike:
                if have and any(q == p or q.startswith(p + ".") for q in played):
                    say(f"{a} {ours['name']}: has no part like {theirs['parts'][p]['name']}, so that is added at the end")
                elif have:
                    continue
                n = len(children(ours, a, up_a)) + 1
                alike[p] = f"{up_a}.{n}"
                ours["parts"][alike[p]] = dict(theirs["parts"][p])
            else:
                fill(ours["parts"][alike[p]], theirs["parts"][p], alike[p], say)
            to[p] = alike[p]
            walk(alike[p], p)
    fill(ours, theirs, a, say)
    walk(a, b)
    return to


# Recordings --------------------------------------------------------------------

def moved_to(rec, song, at, name):
    """A recording with new numbers for its songs and what they play. Its parts get theirs at the end."""
    new = lambda k: song[k] if k in song else f"M{name}/{k}" if MISSING.fullmatch(k) else f"{name}/{k}"
    return {**rec, "tracks": {new(k): {**t, "plays": list(dict.fromkeys(p for old in t["plays"] for p in at(old)))} if k in song or MISSING.fullmatch(k)
                              else moved_to(t, song, at, name) for k, t in rec["tracks"].items()}}


def said(rec):
    return {f: sorted(map(str, rec[f].items() if isinstance(rec[f], dict) else many(rec[f]))) for f in PLAYED if rec.get(f)}


def present(tracks):
    """Without the missing ones: what one batch has no file of may be in the other."""
    return {k: t if "tracks" not in t else {**t, "tracks": present(t["tracks"])} for k, t in tracks.items() if not k.startswith("M")}


def add(ours, theirs, name):
    """Put the tracks of a recording on another one of the same album. If other people play, each gets a part."""
    if said(ours) != said(theirs):
        for rec, key in ((ours, "ours"), (theirs, "theirs")):
            if said(rec):
                notes = rec.get("notes") if isinstance(rec.get("notes"), dict) else {}
                part = {f: rec.pop(f) for f in PLAYED if f in rec} | {"tracks": rec["tracks"]}
                if about := {f: notes.pop(f) for f in PLAYED if f in notes}:
                    part["notes"] = about
                rec["tracks"] = {f"{name}/{key}": part}
    ours["tracks"] = present(ours["tracks"] | theirs["tracks"])
    if tags := list(dict.fromkeys(many(ours.get("tags")) + many(theirs.get("tags")))):
        ours["tags"] = tags


def numbered(id, rec, absent):
    """Parts are R1.1 and R1.2, missing tracks are M1 and M2 through all of them, and a track that only plays something is written as that."""
    tracks, n = {}, 0
    for k, t in rec["tracks"].items():
        if k.startswith("S"):
            tracks[k] = t if set(t) - {"plays"} else t["plays"]
        elif k.startswith("M"):
            tracks[f"M{next(absent)}"] = t if set(t) - {"plays"} else t["plays"]
        else:
            n += 1
            tracks[f"{id}.{n}"] = numbered(f"{id}.{n}", t, absent)
    return {**rec, "tracks": tracks}


def merge(batches, settled=None, credited=None, say=print):
    settled = settled or {}
    count = everyone(batches)
    keep = same_people(count, credited or {}, settled.get("people"))
    rename(batches, keep)
    songs = [s for _, rows, _ in batches for s in rows]
    place = {s["song"]: f"S{i}" for i, s in enumerate(songs, 1)}
    out = {"about": f"{len(batches)} batches: " + " ".join(str(d.get("about") or "") for _, _, d in batches), "groups": [],
           "works": {}, "recordings": {}, "skipped": {}}
    out["groups"] = sorted({keep.get(n, n) for _, _, doc in batches for n in (" ".join(str(g).split()) for g in many(doc.get("groups")))})
    works, recs, skipped = out["works"], out["recordings"], out["skipped"]
    known, moved = {}, {}    # what identifies a work: the new ids that have it; (batch, id): new id
    songs_by, by, told = {}, {}, {}    # a bare title: new ids; new id: who performs it; new id: what it was in the batches
    acts = {name: performing(doc) for name, _, doc in batches}
    fits = lambda key, a, b: key[0] == "mb" or not numbers_differ(a, b) and not (number(a) and number(b) and number(a) != number(b))
    apart = {frozenset(map(str, pair)) for pair in settled.get("different") or ()}
    unsure = []
    first = {other: best for best, others in (settled.get("works") or {}).items() for other in many(others)}
    order_of = [(name, id, c) for name, _, doc in batches for id, c in doc["works"].items()]
    # The fullest account of a work goes first, and the others are fitted into it
    order_of.sort(key=lambda x: (f"{x[0]}/{x[1]}" in first, -len(x[2]["parts"])))
    plays = {name: {p for _, t in nodes(doc["recordings"]) for p in t.get("plays", ())} for name, _, doc in batches}
    for name, id, c in order_of:
        c = {**c, "parts": dict(c["parts"])}
        title = (plain(c["name"]), *sorted(plain(str(n)) for n in many(c.get("composer"))), "arranged by", *sorted(plain(str(n)) for n in many(c.get("arranger"))))
        keys = [("mb", number(c))] * bool(number(c)) + [title] * bool(many(c.get("composer")))
        hit = moved.get(tuple(first.get(f"{name}/{id}", "/").split("/"))) or next((x for k in keys for x in known.get(k, ()) if fits(k, works[x], c)), None)
        who, at = acts[name].get(id, set()), f"{name}/{id}"
        same = songs_by.setdefault(plain(bare(c["name"])), []) if is_song(c) else []
        if not hit:
            for other in same:
                if number(c) and number(works[other]) or any(frozenset((at, x)) in apart for x in told[other]):
                    continue    # MusicBrainz tells them apart, or somebody did
                ours, theirs = writers(works[other]), writers(c)
                if ours & theirs or not (ours and theirs) and who & by[other]:
                    hit = other
                    works[hit]["name"] = min(works[hit]["name"], c["name"], key=len)
                    break
                if not (ours and theirs) or who & by[other]:
                    unsure.append((other, at))
        if hit and number(c) and number(works[hit]) and number(c) != number(works[hit]) and f"{name}/{id}" not in first:
            hit = None     # of one name, but MusicBrainz tells them apart
        if hit:
            to = join(works[hit], hit, c, id, {p for p in plays[name] if p.split(".")[0] == id}, say)
        else:
            new = f"W{len(works) + 1}"
            to = {id: new} | {p: new + p[len(id):] for p in c["parts"]}
            works[new] = {**c, "parts": {to[p]: v for p, v in c["parts"].items()}}
            hit = new
        if is_song(c) and hit not in same:
            same.append(hit)
        by.setdefault(hit, set()).update(who)
        told.setdefault(hit, []).append(at)
        for k in keys:
            if hit not in known.setdefault(k, []):
                known[k].append(hit)
        moved |= {(name, a): b for a, b in to.items()}

    for other, at in unsure:
        new = moved[tuple(at.split("/"))]
        if new != other:
            say(f"the same song? {told[other][0]} / {at}: " + " / ".join(
                f"{works[x]['name']}, by {', '.join(map(str, many(works[x].get('composer')))) or 'unknown'}, with {', '.join(sorted(by[x])) or 'nobody known'}" for x in (other, new)))

    def plays_now(name, id):
        """If another batch divides the work further, a track that played it whole plays all of its parts."""
        def leaves(p):
            below = children(works[p.split(".")[0]], p, p)
            return [x for c in below for x in leaves(c)] or [p]
        new = moved[name, id]
        if (now := leaves(new)) != [new]:
            say(f"{new} {works[new.split('.')[0]]['name']}: has parts elsewhere, so a track that played {new} now plays {', '.join(now)}")
        return now

    for name, rows, doc in batches:
        song = {f"S{i}": place[s["song"]] for i, s in enumerate(rows, 1)}
        for id, r in doc["recordings"].items():
            r = moved_to(r, song, lambda p: plays_now(name, p), f"{name}/{id}")
            if hit := next((x for x in recs.values() if number(r) and number(r) == number(x)), None):
                say(f"{hit.get('name')}: {name}/{id} is on the same album, so they are one recording, without any missing tracks")
                if (a := hit.get("released")) != (b := r.get("released")) and year(b):
                    say(f"{hit.get('name')}: released is {a}, and in {name}/{id} {b}. Took the later")
                    if (year(b), str(b)) > (year(a) or 0, str(a)):
                        hit["released"] = b
                        notes = {k: v for k, v in hit["notes"].items() if k != "released"} if isinstance(hit.get("notes"), dict) else {}
                        if isinstance(r.get("notes"), dict) and "released" in r["notes"]:
                            notes["released"] = r["notes"]["released"]
                        if not isinstance(hit.get("notes"), str):
                            hit["notes"] = notes
                add(hit, r, f"{name}/{id}")
            else:
                recs[f"R{len(recs) + 1}"] = r
        skipped |= {song[s]: why for s, why in (doc.get("skipped") or {}).items()}
    absent = itertools.count(1)
    out["recordings"] = {id: numbered(id, r, absent) for id, r in recs.items()}
    for c in works.values():
        c["parts"] = {p: c["parts"][p] for p in sorted(c["parts"], key=order)}
        if not c["parts"]:
            del c["parts"]
    return {k: v for k, v in out.items() if v}, songs, {k: v for k, v in keep.items() if k != v}


def doubts(names):
    """Pairs of names that could be one."""
    from import_batch import alike
    names = sorted(set(names))
    return [(a, b) for i, a in enumerate(names) for b in names[i + 1:] if alike(a, b, words=True)]


def main(folder, out):
    batches = load(folder)
    mb = MusicBrainz(DB) if DB.exists() else None
    for _, _, doc in batches if mb else ():
        for kind, section in (("work", "works"), ("release", "recordings")):
            for thing in things(doc, section):
                if number(thing):
                    mb.entry(kind, int(number(thing)))
    settled = yaml.safe_load((folder / "same.yaml").read_text()) if (folder / "same.yaml").exists() else {}
    before = sum(len(d["works"]) for _, _, d in batches)
    doc, songs, renamed = merge(batches, settled, mb.people if mb else {}, lambda text: print("look at:", text))
    out.with_suffix(".yaml").write_text(yaml.safe_dump(doc, allow_unicode=True, sort_keys=False, width=140))
    out.with_suffix(".songs.jsonl").write_text("".join(json.dumps(s, ensure_ascii=False) + "\n" for s in songs))
    print(*(f"renamed: {a} -> {b}" for a, b in sorted(renamed.items())), sep="\n")
    apart = {frozenset(map(str, pair)) for pair in settled.get("different") or ()}
    people = {n for section, fields in PEOPLE.items() for t in things(doc, section) for f in fields for n in names_in(t, f)}
    print(*(f"the same? {a} / {b}" for a, b in doubts(people) if frozenset((a, b)) not in apart), sep="\n")
    print(f"{before} works became {len(doc['works'])}, with {len(doc['recordings'])} recordings of {len(songs)} songs")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
