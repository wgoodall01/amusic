# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2", "jsonschema", "pyyaml"]
# ///
"""Have agents describe songs: many at once, each with a batch of its own.

    uv run prototype/describe.py split SONGS.jsonl FOLDER       a folder for each batch, with all its agent needs
    uv run prototype/describe.py run FOLDER [--workers 16] [--model gpt-6.1-terra] [--effort medium]

run starts the Codex CLI for each batch that isn't finished, so it can be stopped and started again.
Then merge_batches.py makes one batch of them all.
"""
import argparse, json, re, shlex, shutil, subprocess, sys, time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import batch_yaml
from lookup import DB, WROTE, Lookup

HERE = Path(__file__).parent
MOST = 60   # songs in a batch. An album is never split, so a big one makes a big batch
ABOUT = (HERE.parent / "METADATA_GUIDE.md").read_text() + """
## The reference

You have a copy of **MusicBrainz**, an encyclopedia of recorded music written by volunteers: two million
works and their authors, and who played on which recording. Use it as you would a reference book on the
shelf: to fill in what you do not know, and to check what you are not sure of. It is strong on who wrote
the music and the words, on the parts of classical works, and on casts. It rarely says when a work was
composed. It has mistakes and gaps, so weigh it against what you know.

What it has on each piece is already on the pages, under the songs, on lines that start with `mb`. A script
found these by title and name, so now and then one is a different piece with the same title, or another edition.

`./lookup` searches it. Case, accents and punctuation do not matter.

```
./lookup work "How High the Moon"              who wrote it, its main parts, its earliest recording
./lookup work Tosca Puccini                    the same, only by that person
./lookup recording "Vissi d'arte" Callas       who performed it and when
./lookup release Tosca "de Sabata"             a whole album: its cast, and when it was recorded
./lookup parts Tosca Puccini                   every act, scene and aria
./lookup tracks Tosca "de Sabata"              the album's tracks
```

Ask many things at once with `./lookup -`, a line for each:

```
./lookup - <<END
work | How High the Moon
work | Tosca | Puccini
release | Tosca | de Sabata
END
```
"""
ASK = """You are describing somebody's songs for amusic, a music library. guide.md explains what that means and how to go about it: read all of it first.

Here are your pages. Write page NN to batch/NN.yaml, by hand, all of them in one go. Then run ./check, which says what is wrong and what is still open, and put that right.

"""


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
        return re.sub(r"\W", "", name.split()[-1]) if name and name.split() else None

    def work(self, name, who):
        look, out = self.cursor(), []
        for id, title, kind, key, comment, n in look.works(name, who, 2) or (look.works(name, None, 2) if who else []):
            if credits := look.credits("work_credit", "work_id", id, WROTE):
                year = None if who else look.all("SELECT min(first_released) FROM recording JOIN recording_work ON recording_id = id WHERE work_id = ?", id)[0][0]
                out.append((n, f"work, mb {id}: {title}" + (f" [{comment}]" if comment else "") + f": {'; '.join(credits)}"
                            + (f"; earliest release {year}" if year else "") + f"; {n} recordings"))
            if who and out:
                break
        return [text for n, text in out if n * 10 >= out[0][0]]

    def performance(self, name, who):
        first, *rest = self.cursor().release(name, who, 1)
        return [f"album: {first[8:]}"] + ["  " + line.strip().replace("on its tracks, ", "") for line in rest] if rest else []

    def dates(self, name, who):
        look = self.cursor()
        years = look.all("""SELECT DISTINCT c.begin_year FROM recording r JOIN recording_credit c ON c.recording_id = r.id
            WHERE r.plain = ? AND contains(plain(r.artist), ?) AND c.begin_year IS NOT NULL ORDER BY 1 LIMIT 8""", look.plain(name), look.plain(who))
        return [f"recordings of it by {who} are from {', '.join(str(y) for y, in years)}"] if years else []

    def album(self, name, who):
        look = self.cursor()
        found = look.all("""WITH r AS (SELECT *, (SELECT count(*) FROM track WHERE release_id = release.id) AS n FROM release WHERE plain = ? AND contains(plain(artist), ?))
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

def split(songs):
    """Whole albums, next to others by the same composer, up to MOST songs together."""
    albums = {}
    for s in songs:
        albums.setdefault((s.get("album"), s["path"].rsplit("/", 1)[0]), []).append(s)
    main = lambda rows: Counter(s.get("composer") or "" for s in rows).most_common(1)[0][0]
    out = []
    for rows in sorted(albums.values(), key=lambda rows: (main(rows), rows[0].get("album") or "", -len(rows))):
        if not out or len(out[-1]) + len(rows) > MOST:
            out.append([])
        out[-1] += rows
    return out


def prepare(folder, songs, library, media, musicbrainz):
    """What an agent finds in its folder: guide.md, its songs in pages, ./check and ./lookup."""
    for name in ("songs", "batch"):
        (folder / name).mkdir(parents=True)
    (folder / "songs.jsonl").write_text("".join(json.dumps(s, ensure_ascii=False) + "\n" for s in songs))
    (folder / "guide.md").write_text(ABOUT)
    notes = Notes(songs, musicbrainz)
    for i, page in enumerate(batch_yaml.pages(songs), 1):
        (folder / f"songs/{i:02}.txt").write_text(notes.on(page))
    python = f"{shlex.quote(sys.executable)} -B"
    q = lambda p: shlex.quote(str(Path(p).expanduser().absolute()))
    for name, command in (
        ("check", f"{python} {q(HERE / 'import_batch.py')} --library {q(library)} --media {q(media)} --musicbrainz {q(musicbrainz)} --songs songs.jsonl \"$@\" batch"),
        ("lookup", f"MUSICBRAINZ={q(musicbrainz)} {python} {q(HERE / 'lookup.py')} \"$@\""),
    ):
        (folder / name).write_text(f'#!/bin/bash\ncd "$(dirname "$0")"\n{command}\n')
        (folder / name).chmod(0o755)


# Agents -----------------------------------------------------------------------

def check(folder):
    """(is it finished, what is wrong)"""
    done = subprocess.run(["./check"], cwd=folder, capture_output=True, text=True)
    errors = [line for line in done.stdout.splitlines() if line.startswith("error")]
    return done.returncode == 0, "\n".join(errors) or done.stderr[-2000:]


def describe(folder, args):
    start, thread = time.time(), None
    pages = "\n\n".join(f"=== Page {p.stem}\n{p.read_text()}" for p in sorted((folder / "songs").glob("*.txt")))
    text = ASK + pages
    with (folder / "log.jsonl").open("a") as log:
        for _ in range(5):
            command = [args.codex, "exec", *(["resume", thread] if thread else []), "--json", "--skip-git-repo-check", "-m", args.model,
                       "-c", f"model_reasoning_effort={args.effort}", "-c", 'web_search="disabled"', "-c", 'sandbox_mode="workspace-write"', "-"]
            done = subprocess.run(command, input=text, capture_output=True, text=True, cwd=folder)
            log.write(done.stdout)
            log.flush()
            for line in done.stdout.splitlines():
                if line.startswith('{"type":"thread.started"'):
                    thread = json.loads(line)["thread_id"]
            finished, text = check(folder)
            if finished or done.returncode:
                break
    why = "" if finished else (done.stdout[-300:] if done.returncode else text[:300])
    print(f"{folder.name}: {'finished' if finished else 'NOT FINISHED'} in {time.time() - start:.0f}s {why}", flush=True)
    return finished


def tokens(folder):
    """{uncached, cached, output}. Codex gives a running total for each conversation."""
    last, thread = {}, None
    for line in (folder / "log.jsonl").read_text().splitlines():
        event = json.loads(line) if line.startswith("{") else {}
        thread = event.get("thread_id", thread)
        if event.get("type") == "turn.completed":
            last[thread] = event["usage"]
    total = sum(map(Counter, last.values()), Counter())
    return Counter(uncached=total["input_tokens"] - total["cached_input_tokens"], cached=total["cached_input_tokens"], output=total["output_tokens"])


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
    p.add_argument("--model", default="gpt-6.1-terra")
    p.add_argument("--effort", default="medium")
    p.add_argument("--codex", default=shutil.which("codex"), help="the Codex CLI, 0.180 or later")
    args = parser.parse_args()
    if args.command == "split":
        if args.folder.exists():
            sys.exit(f"{args.folder} is already there")
        songs = [json.loads(line) for line in args.songs.read_text().splitlines()]
        batches = split(songs)
        name = lambda rows: re.sub(r"[^a-z0-9]+", "-", batch_yaml.plain(rows[0].get("album") or "songs"))[:30].strip("-")
        with ThreadPoolExecutor(3) as pool:
            list(pool.map(lambda b: prepare(args.folder / f"{b[0]:02}-{name(b[1])}", b[1], args.library, args.media, args.musicbrainz), enumerate(batches, 1)))
        print(f"{len(songs)} songs in {len(batches)} batches: {', '.join(str(len(b)) for b in batches)}")
    else:
        folders = sorted(p.parent for p in args.folder.glob("*/songs.jsonl"))
        todo = [f for f in folders if not check(f)[0]]
        with ThreadPoolExecutor(args.workers) as pool:
            done = list(pool.map(lambda f: describe(f, args), todo))
        used = sum((tokens(f) for f in folders if (f / "log.jsonl").exists()), Counter())
        print(f"{len(folders) - len(todo) + sum(done)} of {len(folders)} batches finished. Tokens: " + ", ".join(f"{n:,} {k}" for k, n in used.items()))
        sys.exit(not all(done))
