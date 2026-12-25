# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2", "pyyaml"]
# ///
"""Make one batch of many that were written apart, so that everything in it is there once.

    uv run prototype/merge_batches.py FOLDER OUT        FOLDER is what describe.py filled. Writes OUT.yaml and OUT.songs.jsonl

Two compositions are the same if they have the same MusicBrainz entry, or the same name, composer and
arranger. Two names are the same person if MusicBrainz credits one artist with both. What it can't tell,
it prints: pairs of names that are a lot alike. Settle those in FOLDER/same.yaml, and run it again:

    people: {Arnold Schoenberg: [Arnold Schönberg]}       the name to keep, and those that become it
    compositions: {02/C5: [07/C1]}                        likewise, by batch and number
"""
import json, sys
from collections import Counter
from pathlib import Path

import yaml

import batch_yaml
from batch_yaml import NONE, UNKNOWN, many, order
from mbids import DB, MusicBrainz, plain

PEOPLE = {"compositions": ("composer", "arranger", "librettist"), "recordings": ("conductor", "soloists", "groups", "artists"), "albums": ("artist",)}
number = lambda thing: str(thing["mb"]) if str(thing.get("mb") or "").isdigit() else None


def load(folder):
    """[(name, songs, document)], with every composition and part a dict."""
    out = []
    for songs in sorted(folder.glob("*/songs.jsonl")):
        doc, wrong = batch_yaml.read({p.name: p.read_text() for p in sorted((songs.parent / "batch").glob("*.yaml"))})
        if wrong:
            sys.exit(f"{songs.parent.name}: {wrong[0][2]}")
        dicts = lambda things: {k: dict(v) if isinstance(v, dict) else {"name": v} for k, v in (things or {}).items()}
        for section in PEOPLE:
            doc[section] = dicts(doc.get(section))
        for c in doc["compositions"].values():
            c["parts"] = dicts(c.get("parts"))
        out.append((songs.parent.name.split("-")[0], [json.loads(line) for line in songs.read_text().splitlines()], doc))
    return out


# People -----------------------------------------------------------------------

def names_in(thing, field):
    return [str(n) for n in (thing[field] if isinstance(thing.get(field), dict) else many(thing.get(field)))]


def everyone(batches):
    count = Counter()
    for _, _, doc in batches:
        for section, fields in PEOPLE.items():
            for thing in doc[section].values():
                count.update(" ".join(n.split()) for f in fields for n in names_in(thing, f))
    return count


def same_people(count, credited, settled):
    """{name: the name to use}. credited: {plain name: MBIDs}. settled: what a person decided."""
    keep, by = {}, {}
    for name in count:
        ids = credited.get(plain(name), ())
        by.setdefault(next(iter(ids)) if len(ids) == 1 else plain(name), []).append(name)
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
            for thing in doc[section].values():
                for f in fields:
                    v = thing.get(f)
                    if isinstance(v, dict):
                        thing[f] = {new(n): role for n, role in v.items()}
                    elif many(v):
                        thing[f] = list(dict.fromkeys(map(new, many(v))))


# Compositions -----------------------------------------------------------------

def children(comp, id, above):
    depth = above.count(".") + 1
    return [p for p in sorted(comp["parts"], key=order) if p.startswith(above + ".") and p.count(".") == depth]


def fill(ours, theirs, at, say):
    """Take over what we don't know. Say where the two disagree."""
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


def join(ours, a, theirs, b, played, say):
    """Fit composition b into a. Returns {b's ids: a's ids}. played: the parts of b that songs play."""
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


def rejoin(comps, recs, albums, album, say):
    """A recording that was split, because it goes over two pages: the same people, year and album, but other parts."""
    whole = {}
    for id, r in list(recs.items()):
        on = {album[s] for s in r["tracks"]}
        who = json.dumps({k: v for k, v in r.items() if k not in ("tracks", "notes", "tags")}, sort_keys=True)
        plays = {p for ps in r["tracks"].values() for p in ps}
        first = whole.setdefault((who, *sorted(map(str, on))), id)
        ours = recs[first]
        if first == id or None in on or plays & {p for ps in ours["tracks"].values() for p in ps}:
            continue
        ours["tracks"] = dict(sorted((ours["tracks"] | r["tracks"]).items(), key=lambda t: [order(p) for p in t[1]]))
        if r.get("notes"):
            ours["notes"] = r["notes"] | ours.get("notes", {})
        if tags := list(dict.fromkeys(many(ours.get("tags")) + many(r.get("tags")))):
            ours["tags"] = tags
        comp = comps[ours["of"].split(".")[0]]
        if {p for ps in ours["tracks"].values() for p in ps} >= set(comp.get("parts", {})) and "excerpt" in many(ours.get("tags")):
            ours["tags"] = [t for t in ours["tags"] if t != "excerpt"]
        for a in albums.values():
            a["recordings"] = list(dict.fromkeys(first if x == id else x for x in a["recordings"]))
        del recs[id]
        say(f"{first} {comp['name']}: is one recording with {id}, which has other parts of it")


def merge(batches, settled=None, credited=None, say=print):
    settled = settled or {}
    count = everyone(batches)
    keep = same_people(count, credited or {}, settled.get("people"))
    rename(batches, keep)
    songs = [s for _, rows, _ in batches for s in rows]
    place = {s["song"]: f"S{i}" for i, s in enumerate(songs, 1)}
    out = {"about": f"{len(batches)} batches: " + " ".join(str(d.get("about") or "") for _, _, d in batches), "compositions": {}, "recordings": {}, "albums": {}, "skipped": {}}
    comps, recs, albums, skipped = out["compositions"], out["recordings"], out["albums"], out["skipped"]
    known, moved = {}, {}    # what identifies a composition: its new id; (batch, id): new id
    first = {other: best for best, others in (settled.get("compositions") or {}).items() for other in many(others)}
    order_of = [(name, id, c) for name, _, doc in batches for id, c in doc["compositions"].items()]
    # The fullest account of a work goes first, and the others are fitted into it
    order_of.sort(key=lambda x: (f"{x[0]}/{x[1]}" in first, -len(x[2]["parts"])))
    plays = {name: {p for r in doc["recordings"].values() for ps in (r.get("tracks") or {}).values() for p in many(ps)} for name, _, doc in batches}
    for name, id, c in order_of:
        c = {**c, "parts": dict(c["parts"])}
        title = (plain(c["name"]), *sorted(plain(str(n)) for n in many(c.get("composer"))), "arranged by", *sorted(plain(str(n)) for n in many(c.get("arranger"))))
        keys = [("mb", number(c))] * bool(number(c)) + [title] * bool(many(c.get("composer")))
        hit = moved.get(tuple(first.get(f"{name}/{id}", "/").split("/"))) or next((known[k] for k in keys if k in known), None)
        if hit and number(c) and number(comps[hit]) and number(c) != number(comps[hit]) and f"{name}/{id}" not in first:
            hit = None     # of one name, but MusicBrainz tells them apart
        if hit:
            to = join(comps[hit], hit, c, id, {p for p in plays[name] if p.split(".")[0] == id}, say)
        else:
            new = f"C{len(comps) + 1}"
            to = {id: new} | {p: new + p[len(id):] for p in c["parts"]}
            comps[new] = {**c, "parts": {to[p]: v for p, v in c["parts"].items()}}
            hit = new
        for k in keys:
            known.setdefault(k, hit)
        moved |= {(name, a): b for a, b in to.items()}
    for c in comps.values():
        c["parts"] = {p: c["parts"][p] for p in sorted(c["parts"], key=order)}
        if not c["parts"]:
            del c["parts"]
    album = {}
    for name, rows, doc in batches:
        album |= {place[s["song"]]: s.get("album") for s in rows}
        song = {f"S{i}": place[s["song"]] for i, s in enumerate(rows, 1)}
        there = {}
        for id, r in doc["recordings"].items():
            there[id] = f"R{len(recs) + 1}"
            at = lambda p: moved[name, p]
            recs[there[id]] = {**r, "of": at(r["of"]), "tracks": {song[s]: [at(p) for p in many(ps)] for s, ps in r["tracks"].items()}}
        for a in doc["albums"].values():
            listed = [there[r] for r in many(a.get("recordings"))]
            hit = next((b for b in albums.values() if number(a) and number(a) == number(b)), None)
            if hit:
                hit["recordings"] += [r for r in listed if r not in hit["recordings"]]
            else:
                albums[f"A{len(albums) + 1}"] = {**a, "recordings": listed}
        skipped |= {song[s]: why for s, why in (doc.get("skipped") or {}).items()}
    rejoin(comps, recs, albums, album, say)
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
        for kind, section in (("work", "compositions"), ("release", "albums")):
            for thing in doc[section].values():
                if number(thing):
                    mb.entry(kind, int(number(thing)))
    settled = yaml.safe_load((folder / "same.yaml").read_text()) if (folder / "same.yaml").exists() else {}
    before = sum(len(d["compositions"]) for _, _, d in batches)
    doc, songs, renamed = merge(batches, settled, mb.people if mb else {}, lambda text: print("look at:", text))
    out.with_suffix(".yaml").write_text(yaml.safe_dump(doc, allow_unicode=True, sort_keys=False, width=140))
    out.with_suffix(".songs.jsonl").write_text("".join(json.dumps(s, ensure_ascii=False) + "\n" for s in songs))
    print(*(f"renamed: {a} -> {b}" for a, b in sorted(renamed.items())), sep="\n")
    apart = {frozenset(pair) for pair in settled.get("different", [])}
    people = {n for section, fields in PEOPLE.items() for t in doc.get(section, {}).values() for f in fields for n in names_in(t, f)}
    print(*(f"the same? {a} / {b}" for a, b in doubts(people) if frozenset((a, b)) not in apart), sep="\n")
    print(f"{before} compositions became {len(doc['compositions'])}, with {len(doc['recordings'])} recordings of {len(songs)} songs")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
