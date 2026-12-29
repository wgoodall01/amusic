# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Find what our songs are in MusicBrainz, by ids in the files that can only mean one thing.

    uv run prototype/mbids.py data/batches/NAME.songs.jsonl [--media FOLDER]

It adds mb_recording to a song, and mb_release, where the file has an ISRC that names one recording,
or the table of contents of the CD it came from is that of a release. It never goes by a name or a
length: whoever writes the batch does that. Then import_batch.py stores the ids. All of these are
MBIDs, MusicBrainz's permanent ids, so https://musicbrainz.org/recording/MBID is the page of one.
"""
import argparse, json, re, subprocess, sys, unicodedata
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

DB = Path(__file__).parent.parent / "data/musicbrainz.duckdb"


def plain(name):
    """Without case, accents or punctuation."""
    name = "".join(c for c in unicodedata.normalize("NFKD", name.casefold()) if not unicodedata.combining(c))
    return " ".join(re.findall(r"\w+", name))


def originals(all, work):
    """What a work is an arrangement of, or based on: (relation, its name, who composed it: {id: name}). A part of a work is by who composed the whole."""
    out = []
    for relation, id, name in all("""SELECT DISTINCT l.relation, w.id, w.name FROM work_link l JOIN work w ON w.id = l.work_id
            WHERE l.other_id = ? AND l.relation IN ('arrangement', 'orchestration', 'based on') ORDER BY ALL LIMIT 6""", work):
        above, composers = [id], {}
        for _ in range(6):
            composers = dict(all("SELECT artist_id, any_value(artist) FROM work_credit WHERE list_contains(?::BIGINT[], work_id) AND role = 'composer' GROUP BY 1 ORDER BY 2", above))
            if composers or not above:
                break
            above = [i for i, in all("SELECT DISTINCT work_id FROM work_link WHERE relation = 'parts' AND list_contains(?::BIGINT[], other_id)", above)]
        out.append((relation, name, composers))
    return out


class MusicBrainz:
    def __init__(self, path=DB):
        import duckdb
        self.db = duckdb.connect(str(path), read_only=True)
        self.people = {}    # plain name: MBIDs of the people credited so on the entries asked for

    def all(self, sql, *args):
        return self.db.execute(sql, args).fetchall()

    def entry(self, kind, id):
        """A work or a release, by its number: (MBID, its names, who is credited), or None."""
        found = self.all(f"SELECT gid, name FROM {kind} WHERE id = ?", id)
        if not found:
            return None
        names = [found[0][1]]
        if kind == "work":
            names += [n for n, in self.all("SELECT name FROM work_alias WHERE work_id = ?", id)]
            credited = "SELECT artist_id FROM work_credit WHERE work_id = $1"
        else:
            credited = """SELECT artist_id FROM release_credit WHERE release_id = $1
                UNION SELECT artist_id FROM track JOIN recording_credit USING (recording_id) WHERE release_id = $1"""
        who = set()
        for name, gid in self.all(f"""SELECT name, gid FROM artist WHERE id IN ({credited})
                UNION SELECT b.name, a.gid FROM artist_alias b JOIN artist a ON a.id = b.artist_id WHERE a.id IN ({credited})""", id):
            self.people.setdefault(plain(name), set()).add(gid)
            who.add(plain(name))
        return found[0][0], names, who

    def years(self, work):
        """When a work was written, and when a recording of it first came out: ({years}, year or None)."""
        written = set()
        for a, b in self.all("SELECT DISTINCT begin_year, end_year FROM work_credit WHERE work_id = ?", work):
            written |= set(range(a or b, (b or a) + 1)) if a or b else set()
        return written, self.all("SELECT min(first_released) FROM recording JOIN recording_work ON recording_id = id WHERE work_id = ?", work)[0][0]

    def originals(self, work):
        """What it is an arrangement of, or based on: [(relation, name, its composers, every name that they go by)]"""
        return [(relation, name, list(by.values()), {plain(n) for n, in self.all("""SELECT name FROM artist WHERE list_contains($1::BIGINT[], id)
            UNION SELECT name FROM artist_alias WHERE list_contains($1::BIGINT[], artist_id)""", list(by))}) for relation, name, by in originals(self.all, work)]

    def called(self, name, people):
        """Works of that name by one of these people: [(id, name, comment)]. What is in brackets doesn't count."""
        return self.all("""SELECT DISTINCT w.id, w.name, w.comment FROM work w JOIN work_credit c ON c.work_id = w.id
            WHERE w.plain = ? AND c.artist_id IN (SELECT id FROM artist WHERE list_contains($2::VARCHAR[], plain) UNION SELECT artist_id FROM artist_alias WHERE list_contains($2::VARCHAR[], plain))
            ORDER BY 1 LIMIT 5""".replace("?", "$1"), plain(re.sub(r"\s*[(\[].*?[)\]]", "", name)), [plain(str(p)) for p in people]) if people else []

    def by_isrc(self, isrc):
        found = self.all("SELECT DISTINCT r.gid FROM isrc JOIN recording r ON r.id = recording_id WHERE isrc = ?", isrc)
        return found[0][0] if len(found) == 1 else None

    def by_disc(self, offsets, leadout, track):
        """(recording, release), each only if there is just one."""
        found = self.all("""SELECT DISTINCT l.gid, r.gid FROM disc d JOIN release l ON l.id = d.release_id
            LEFT JOIN track t ON t.release_id = d.release_id AND t.disc = d.disc AND t.position = ?
            LEFT JOIN recording r ON r.id = t.recording_id WHERE d.offsets = ? AND d.leadout = ?""", track, offsets, leadout)
        releases, recordings = {a for a, _ in found}, {b for _, b in found if b}
        return (*recordings,)[0] if len(recordings) == 1 else None, (*releases,)[0] if len(releases) == 1 else None


def tags(path):
    out = subprocess.run(["ffprobe", "-v", "quiet", "-export_all", "1", "-show_format", "-of", "json", f"file:{path}"], capture_output=True, stdin=subprocess.DEVNULL)
    return json.loads(out.stdout or "{}").get("format", {}).get("tags", {})


def match(mb, tags):
    """What a file's own ids say it is."""
    out = {}
    isrc = re.search(r"isrc:(\w{12})", tags.get("xid ", ""))
    if isrc := isrc[1] if isrc else tags.get("TSRC") or tags.get("ISRC"):
        out["mb_recording"] = mb.by_isrc(isrc)
    toc, number = tags.get("iTunes_CDDB_1", "").split("+"), tags.get("iTunes_CDDB_TrackNumber", "").split("/")[0]
    if len(toc) > 3 and number.isdigit():  # freedb id, leadout, how many tracks, where each starts
        recording, out["mb_release"] = mb.by_disc("{" + ",".join(toc[3:]) + "}", int(toc[1]), int(number))
        out["mb_recording"] = out.get("mb_recording") or recording
    return {k: v for k, v in out.items() if v}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Find songs in MusicBrainz by the ids in their files.")
    parser.add_argument("songs", type=Path)
    parser.add_argument("--media", type=Path, default=Path("~/Desktop/amusic/AJGiTunes"), help="the media root")
    parser.add_argument("--musicbrainz", type=Path, default=DB)
    args = parser.parse_args()
    songs = [json.loads(line) for line in args.songs.read_text().splitlines()]
    with ThreadPoolExecutor(8) as pool:
        read = list(pool.map(lambda s: tags(args.media.expanduser() / s["path"]), songs))
    if not any(read):
        sys.exit("ffprobe can't read any of them. Is the media root right?")
    mb = MusicBrainz(args.musicbrainz)
    for song, found in zip(songs, read):
        song.pop("mb_recording", None), song.pop("mb_release", None)
        song |= match(mb, found)
    args.songs.write_text("".join(json.dumps(s, ensure_ascii=False) + "\n" for s in songs))
    print(f"{len(songs)} songs: {sum('mb_recording' in s for s in songs)} recordings and {sum('mb_release' in s for s in songs)} songs' releases found")
