# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2", "jsonschema", "pyyaml"]
# ///
"""Have agents describe songs: many at once, and for a big composer one after the other.

    uv run prototype/describe.py split SONGS.jsonl FOLDER       plans it, and makes a folder for each batch, with all its agents need
    uv run prototype/describe.py run FOLDER [--workers 16] [--first gpt-6.1-terra] [--then gpt-6-luna] [--only NAME]

batches.sql plans it. A composer with many songs is one batch for a chain of agents, or links: each writes the next few pages, and finds all that
the ones before it wrote. The first link sets the example and gets what is hard, so it runs on a better model.

run starts the Codex CLI for each link that isn't finished, so it can be stopped and started again. When the allowance of the ChatGPT plan is used up,
it waits. Then merge_batches.py makes one batch of them all.
"""
import argparse, difflib, json, re, shlex, shutil, subprocess, sys, time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import duckdb

import batch_yaml
from lookup import DB, WROTE, Lookup

HERE = Path(__file__).parent
MOST = 128          # songs for an agent
NOTES = 2048        # bytes that an agent can write to the next
ABOUT = (HERE.parent / "METADATA_GUIDE.md").read_text()
ASK = """

---

That was guide.md. You are describing somebody's songs for amusic, a music library, as it says.

Your pages are below. For each piece, first look up what the page doesn't confirm in MusicBrainz, with ./sql: many queries in one call. You may not write down anything that you only remember: what no source tells is unknown. Only `composed` may come from memory, with the note that the guide gives. Then write page NN to batch/NN.yaml, by hand, one page after the other. They are also in songs/NN.txt, if you need to read one again. When all are written, run ./check, which says what is wrong and what is still open, and put that right.

"""
AFTER = """You are link {n} of a chain of {of}. The agents before you described the first {songs} songs of this composer, in {pages}. Yours go on in the same document, with the same numbers. This is what is there:

"""
BEFORE = """Another agent goes on after you with the next songs of this composer, and will do as you did. When you are done, write notes.md for it, as the guide says.

"""

# DuckDB's own command line, on MusicBrainz. Many agents ask at once, and a query without a LIMIT can answer with millions of rows
SQL = """if [ $# -gt 0 ]; then printf '%s;\\n' "$@"; else cat; fi |
{duckdb} -readonly -list -nullvalue '' -cmd "SET threads = 4; SET memory_limit = '4GB'; SET temp_directory = '${{TMPDIR:-/tmp}}'" {db} 2>&1 |
awk 'NR <= 600 {{ print substr($0, 1, 1200) }} NR == 601 {{ print "... cut off after 600 lines. Give every query a LIMIT, and ask the rest again" }}'"""


# What MusicBrainz has on each song, to print under it ------------------------

class Notes:
    """The likeliest entries, by title and name. The agent decides which of them it is, if any."""

    def __init__(self, songs, path):
        self.songs, base = songs, Lookup(path)
        self.cursor = lambda: base.sharing()
        self.of_song, self.of_album = {}, {}
        for i, s in enumerate(songs, 1):
            artist = re.split(r"[;:/]", s.get("artist") or "")[0].strip()
            asks = [("work", self.title(s["name"]), self.last(s.get("composer")))]
            if " - " in s["name"] and s.get("composer") and artist:
                asks.append(("performance", self.title(s["name"]), self.last(artist.split(",")[0])))
            elif artist:
                asks.append(("dates", re.sub(r"\s*\(.*?\)", "", s["name"]), artist))
            self.of_song[f"S{i}"] = asks
            whose = re.split(r"[;:/,]", s.get("album_artist") or s.get("artist") or "")[0]
            self.of_album.setdefault(s.get("album"), ("album", re.sub(r"\s*[\(\[].*?[\)\]]", "", s.get("album") or ""), self.last(whose) or ""))
        todo = list(dict.fromkeys([a for asks in self.of_song.values() for a in asks] + list(self.of_album.values())))
        with ThreadPoolExecutor(4) as pool:
            self.found = dict(zip(todo, pool.map(lambda a: getattr(self, a[0])(*a[1:]), todo)))

    def title(self, name):
        name = re.sub(r"\s*[\(\[].*?[\)\]]", "", name)
        return re.split(r" - |, Op\.|, (?:Act|Scene|Prologue|[IVX]+\b)| in [A-G][ -]|:", name)[0].strip(" ,-")

    def last(self, name):
        name = re.sub(r"^(\w+), .*", r"\1", name or "")     # Strauss, Richard
        return re.sub(r"\W", "", name.split()[-1]) if name.split() else None

    def work(self, name, who):
        look, out = self.cursor(), []
        for id, title, kind, key, comment, n in look.works(name, who, 2) or (look.works(name, None, 2) if who else []):
            if credits := look.credits("work_credit", "work_id", id, WROTE):
                year = None if who else look.all("SELECT min(first_released) FROM recording JOIN recording_work ON recording_id = id WHERE work_id = ?", id)[0][0]
                out.append((n, f"work, mb {id}: {title}" + (f" [{comment}]" if comment else "") + f": {'; '.join(credits + look.originals(id)[:2])}"
                            + (f"; earliest release {year}" if year else "") + f"; {n} recordings"))
            if who and out:
                break
        versions = look.versions(name, who) if who else []
        return [text for n, text in out if n * 10 >= out[0][0]] + ([f"versions and editions of it. Which one is this? " + "; ".join(f"mb {id}: {title} [{comment}]" for id, title, comment in versions)] if len(versions) > 1 else [])

    def performance(self, name, who):
        first, *rest = self.cursor().release(name, who) or [""]
        return [f"album: {first}"] + ["  " + line for line in rest] if rest else []

    def dates(self, name, who):
        look = self.cursor()
        years = look.all("""SELECT DISTINCT c.begin_year FROM recording r JOIN recording_credit c ON c.recording_id = r.id
            WHERE r.plain = ? AND contains(amusic.plain(r.artist), ?) AND c.begin_year IS NOT NULL ORDER BY 1 LIMIT 8""", look.plain(name), look.plain(who))
        return [f"recordings of it by {who} are from {', '.join(str(y) for y, in years)}"] if years else []

    def album(self, name, who):
        look = self.cursor()
        found = look.all("""WITH r AS (SELECT *, (SELECT count(*) FROM track WHERE release_id = release.id) AS n FROM release WHERE plain = ? AND contains(amusic.plain(artist), ?))
            SELECT any_value(name), any_value(artist), year, n, min(id) FROM r GROUP BY year, n ORDER BY year NULLS LAST, n LIMIT 9""", look.plain(name), look.plain(who))
        return [f"releases called {found[0][0]} by {found[0][1]}: " + ", ".join(f"mb {id} ({y or '?'}, {n} tracks)" for *_, y, n, id in found)] if found else []

    def exact(self, song):
        found = self.cursor().all("SELECT id, name FROM release WHERE gid = ?", song["mb_release"]) if song.get("mb_release") else []
        return [f"by its table of contents, the CD of this song is mb {id}: {name}" for id, name in found]

    def on(self, page):
        out, said = [], set()
        for line in page.splitlines():
            out.append(line)
            new = []
            if line.startswith("ALBUM "):
                new = self.found.get(self.of_album.get(line[6:].removesuffix(" (continued)")), [])
            elif m := re.match(r"  (S(\d+))  ", line):
                new = self.exact(self.songs[int(m[2]) - 1])
                for ask in self.of_song[m[1]]:
                    if ask not in said:
                        said.add(ask)
                        new = new + self.found[ask]
            out += [f"      mb  {text[:700]}" for text in new if text not in said]
            said |= {text for text in new if text.startswith("by its table")}
        return "\n".join(out) + "\n"


# Batches ----------------------------------------------------------------------

def plan(songs, musicbrainz):
    """[(its composer if it is a chain, songs, how many of them are on hard albums)], as batches.sql has it. The hard ones come first."""
    db = duckdb.connect()
    db.execute(f"ATTACH '{musicbrainz}' AS mb (READ_ONLY); USE mb")
    db.execute("CREATE TEMP TABLE given (n INT, song VARCHAR, name VARCHAR, album VARCHAR, path VARCHAR, composer VARCHAR)")
    db.executemany("INSERT INTO given VALUES (?, ?, ?, ?, ?, ?)", [(i, s["song"], s["name"], s.get("album"), s["path"], s.get("composer")) for i, s in enumerate(songs)])
    db.execute((HERE / "batches.sql").read_text().replace("$most", str(MOST)))
    out = {}
    for n, batch, who, chained, hard in db.execute("FROM planned").fetchall():
        rows = out.setdefault(batch, (who if chained else None, [], []))
        rows[1].append(songs[n])
        rows[2].append(hard)
    db.close()
    return [(who, rows, sum(hard)) for who, rows, hard in out.values()]


def links(pages, hard, chain):
    """Which pages each agent gets: up to MOST songs, and if it can be, up to the end of an album. The first is hard, and so is any with songs of a hard album."""
    sizes = [len(re.findall(r"^  S\d+  ", p, re.M)) for p in pages]
    out, start, before = [], 0, 0
    while start < len(pages):
        ends = [e for e in range(start + 1, len(pages) + 1) if e == start + 1 or sum(sizes[start:e]) <= MOST]
        whole = [e for e in ends if e == len(pages) or "(continued)" not in pages[e].split("\n")[0]]
        end = next((e for e in reversed(whole) if sum(sizes[start:e]) * 2 >= MOST or e == len(pages)), ends[-1])
        after = before + sum(sizes[start:end])
        out.append({"pages": [start + 1, end], "songs": [before + 1, after], "hard": before < hard or chain and not out, "done": False})
        start, before = end, after
    return out


def prepare(folder, songs, hard, chain, library, media, musicbrainz):
    """What agents find in their folder: guide.md, the songs in pages, ./check and ./sql. links.json says which agent does what."""
    for name in ("songs", "batch"):
        (folder / name).mkdir(parents=True)
    (folder / "songs.jsonl").write_text("".join(json.dumps(s, ensure_ascii=False) + "\n" for s in songs))
    (folder / "guide.md").write_text(ABOUT)
    notes, pages = Notes(songs, musicbrainz), batch_yaml.pages(songs)
    for i, page in enumerate(pages, 1):
        (folder / f"songs/{i:02}.txt").write_text(notes.on(page))
    q = lambda p: shlex.quote(str(Path(p).expanduser().absolute()))
    save(folder, links(pages, hard, chain))
    python = f"{shlex.quote(sys.executable)} -B"
    script(folder, "sql", SQL.format(duckdb=q(shutil.which("duckdb")), db=q(musicbrainz)))
    script(folder, "check_all", f"{python} {q(HERE / 'import_batch.py')} --library {q(library)} --media {q(media)} --musicbrainz {q(musicbrainz)} --songs songs.jsonl \"$@\" batch")


def script(folder, name, command):
    (folder / name).write_text(f'#!/bin/bash\ncd "$(dirname "$0")"\n{command}\n')
    (folder / name).chmod(0o755)


def load(folder):
    return json.loads((folder / "links.json").read_text())


def save(folder, chain):
    (folder / "links.json").write_text(json.dumps(chain, indent=1))


# Agents -----------------------------------------------------------------------

def so_far(folder, link):
    """What the agents before this one made, in as few words as will do: they can look the rest up in batch/."""
    first = link["pages"][0]
    doc, _ = batch_yaml.read({p.name: p.read_text() for p in written(folder, 1, first - 1)})
    many, works, recs = batch_yaml.many, doc.get("works") or {}, doc.get("recordings") or {}
    fields = lambda thing: thing if isinstance(thing, dict) else {"name": thing}
    main = Counter(str(c) for w in works.values() for c in many(fields(w).get("composer"))).most_common(1)
    main = main[0][0] if main else ""
    out = [f"WORKS: number, name, opus or catalog number, mb, parts" + (f". By {main}, if it doesn't say who" if main else "")]
    for id, w in works.items():
        w = fields(w)
        who = [str(c) for c in many(w.get("composer"))]
        out.append(" | ".join([f"{id} {w.get('name')}" + (f", by {', '.join(who) or 'unknown'}" if who != [main] else "") + (f", arranged by {', '.join(map(str, many(w['arranger'])))}" if many(w.get("arranger")) else ""),
                               str(w.get("catalog_no") or w.get("opus_no") or "-"), f"mb {w.get('mb')}", str(len(w.get("parts") or {}))]))
    out += ["", "ALBUMS: number, name, mb, and the page they are on"]
    page = {}
    for p in written(folder, 1, first - 1):
        for id in re.findall(r"^  (R\d+):", p.read_text(), re.M):
            page[id] = p.stem
    out += [f"{id} {r['name']} | mb {r.get('mb')} | {page.get(id)}" for id, r in recs.items() if isinstance(r, dict) and r.get("name")]
    names = Counter(str(n) for _, thing in batch_yaml.nodes(recs) for f in ("album_artist", "conductor", "soloists", "vocalists", "performers") for n in many(list(thing[f]) if isinstance(thing.get(f), dict) else thing.get(f)))
    out += ["", "NAMES of who performs, as they are written: " + ", ".join(n for n, _ in names.most_common(300))]
    last = lambda kind, ids: max((int(n) for i in ids for n in re.findall(rf"^{kind}(\d+)$", str(i))), default=0) + 1
    absent = [k for _, t in batch_yaml.nodes(recs) for k in (t.get("tracks") or {})]
    out += ["", f"Your numbers start at W{last('W', works)}, R{last('R', recs)} and M{last('M', absent)}."]
    if (folder / "notes.md").exists():
        out += ["", "NOTES from the agent before you:", (folder / "notes.md").read_text()]
    return "\n".join(out) + "\n\n"


def written(folder, first, last):
    return [p for p in sorted((folder / "batch").glob("*.yaml")) if p.stem.isdigit() and first <= int(p.stem) <= last]


def check(folder, chain, i):
    """(is link i finished, what is wrong)"""
    done = subprocess.run(["./check"], cwd=folder, capture_output=True, text=True)
    errors = [line for line in done.stdout.splitlines() if line.startswith("error")]
    if i + 1 < len(chain) and not errors:
        size = (folder / "notes.md").stat().st_size if (folder / "notes.md").exists() else 0
        if not size or size > NOTES or (folder / "notes.md").read_text() == chain[i].get("notes"):
            return False, f"error    notes.md: write what the next agent should know, in at most {NOTES} bytes" + (f". It has {size}" if size > NOTES else "")
    return done.returncode == 0, "\n".join(errors) or done.stderr[-2000:]


def used_up(message):
    """Whether Codex refused because the plan's allowance is used up. It comes back by itself."""
    return bool(re.search(r"usage limit|limit reached|rate.?limit|out of credits", message, re.I))


def conversation(log):
    """The last conversation in a link's log, to go on with if the runner was stopped."""
    started = [line for line in log.read_text().splitlines() if line.startswith('{"type":"thread.started"')] if log.exists() else []
    return json.loads(started[-1])["thread_id"] if started else None


def describe(folder, i, args):
    """One link: an agent, until its pages are right."""
    chain, start, tries = load(folder), time.time(), 0
    thread = conversation(folder / f"log-{i + 1:02}.jsonl")
    link, model = chain[i], args.first if chain[i]["hard"] else args.then
    (a, b), (_, last) = link["pages"], link["songs"]
    script(folder, "check", f'./check_all --up-to {last} --from-page {a:02}.yaml "$@"')
    if "notes" not in link:         # kept, so that a second try knows the notes from the link before
        link["notes"] = (folder / "notes.md").read_text() if (folder / "notes.md").exists() else None
        save(folder, chain)
    old = {p.name: p.read_text() for p in written(folder, 1, a - 1)}
    text = ABOUT + ASK
    if i:
        text += AFTER.format(n=i + 1, of=len(chain), songs=chain[i - 1]["songs"][1], pages=f"batch/01.yaml to batch/{a - 1:02}.yaml" if a > 2 else "batch/01.yaml") + so_far(folder, link)
    if i + 1 < len(chain):
        text += BEFORE
    text += "\n\n".join(f"=== Page {n:02}\n{(folder / f'songs/{n:02}.txt').read_text()}" for n in range(a, b + 1))
    if thread:
        text = "Go on where you stopped."
    finished, waited, why = False, 0, ""
    while tries < 5 and not finished:
        command = [args.codex, "exec", *(["resume", thread] if thread else []), "--json", "--skip-git-repo-check", "-m", model,
                   "-c", f"model_reasoning_effort={args.effort}", "-c", 'web_search="disabled"', "-c", 'sandbox_mode="workspace-write"', "-"]
        done = subprocess.run(command, input=text, capture_output=True, text=True, cwd=folder)
        with (folder / f"log-{i + 1:02}.jsonl").open("a") as log:
            log.write(done.stdout)
        for line in done.stdout.splitlines():
            if line.startswith('{"type":"thread.started"'):
                thread = json.loads(line)["thread_id"]
        failed = [line for line in done.stdout.splitlines() if line.startswith(('{"type":"error"', '{"type":"turn.failed"'))] + [done.stderr[-500:]]
        if done.returncode and used_up(" ".join(failed)) and waited < 40:
            waited += 1
            if waited == 1:
                print(f"{folder.name} link {i + 1}: the allowance is used up, so it tries again every 10 minutes", flush=True)
            time.sleep(600)
            text = "Go on where you stopped." if thread else text
            continue
        tries += 1
        finished, why = check(folder, chain, i)
        text = why if not done.returncode or thread else text
        if done.returncode:
            why = " ".join(failed)[-300:]
            time.sleep(20)
    changed = [line for name, before in old.items() for line in difflib.unified_diff(before.splitlines(), (folder / "batch" / name).read_text().splitlines() if (folder / "batch" / name).exists() else [], name, name, f"before link {i + 1}", f"after link {i + 1}", lineterm="", n=2)]
    if changed:
        with (folder / "corrections.diff").open("a") as f:
            f.write("\n".join(changed) + "\n")
    link |= {"done": finished, "model": model, "seconds": round(time.time() - start), "corrected": sum(line.startswith(("+ ", "- ")) for line in changed)}
    save(folder, chain)
    print(f"{folder.name} link {i + 1} of {len(chain)}, {last - link['songs'][0] + 1} songs, {model}: {'finished' if finished else 'NOT FINISHED'} in {link['seconds']}s"
          + (f", and corrected {link['corrected']} lines before it" if changed else "") + (f" {why[:300]}" if not finished else ""), flush=True)
    return finished


def run(folder, args):
    """A chain, from the first link that isn't finished. If one can't be finished, the next can't start."""
    return all(link["done"] or describe(folder, i, args) for i, link in enumerate(load(folder)))


def tokens(folder):
    """{model: {uncached, cached, output}}. Codex gives a running total for each conversation."""
    out = {}
    for i, link in enumerate(load(folder), 1):
        last, thread = {}, None
        log = folder / f"log-{i:02}.jsonl"
        for line in log.read_text().splitlines() if log.exists() else ():
            event = json.loads(line) if line.startswith("{") else {}
            thread = event.get("thread_id", thread)
            if event.get("type") == "turn.completed":
                last[thread] = event["usage"]
        total = sum(map(Counter, last.values()), Counter())
        out.setdefault(link.get("model"), Counter()).update(uncached=total["input_tokens"] - total["cached_input_tokens"], cached=total["cached_input_tokens"], output=total["output_tokens"])
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Have agents describe songs, many at once.")
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("split")
    p.add_argument("songs", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("--library", type=Path, default=HERE.parent / "data/library.db", help="whose tags to use")
    p.add_argument("--media", type=Path, default=Path("~/Desktop/amusic/AJGiTunes"), help="the media root")
    p.add_argument("--musicbrainz", type=Path, default=DB)
    p = commands.add_parser("run")
    p.add_argument("folder", type=Path)
    p.add_argument("--workers", type=int, default=16)
    p.add_argument("--first", default="gpt-6.1-terra", help="the model for the first link of a chain, and for hard albums")
    p.add_argument("--then", default="gpt-6.1-terra", help="the model for the rest")
    p.add_argument("--effort", default="medium")
    p.add_argument("--only", default="", help="only the batches with this in their name")
    p.add_argument("--codex", default=shutil.which("codex"), help="the Codex CLI, 0.180 or later")
    args = parser.parse_args()
    if args.command == "split":
        if args.folder.exists():
            sys.exit(f"{args.folder} is already there")
        songs = [json.loads(line) for line in args.songs.read_text().splitlines()]
        batches = plan(songs, args.musicbrainz)
        name = lambda text: re.sub(r"[^a-z0-9]+", "-", batch_yaml.plain(text))[:30].strip("-")
        folders = [args.folder / f"{i:02}-{name(who or rows[0].get('album') or 'songs')}" for i, (who, rows, _) in enumerate(batches, 1)]
        with ThreadPoolExecutor(3) as pool:
            list(pool.map(lambda b: prepare(b[0], b[1][1], b[1][2], bool(b[1][0]), args.library, args.media, args.musicbrainz), zip(folders, batches)))
        for folder in folders:
            print(f"{folder.name}: " + ", ".join(f"{b['songs'][1] - b['songs'][0] + 1}{' hard' * b['hard']}" for b in load(folder)))
    else:
        folders = [p.parent for p in sorted(args.folder.glob("*/links.json")) if args.only in p.parent.name]
        with ThreadPoolExecutor(args.workers) as pool:      # the longest chain first
            todo = sorted(folders, key=lambda f: -len(load(f)))
            done = list(pool.map(lambda f: run(f, args), todo))
        used = {}
        for folder in folders:
            for model, n in tokens(folder).items():
                used.setdefault(model, Counter()).update(n)
        print(f"{sum(done)} of {len(folders)} batches finished.", *(f"{model}: " + ", ".join(f"{n:,} {k}" for k, n in c.items()) for model, c in used.items() if model), sep="\n")
        sys.exit(not all(done))
