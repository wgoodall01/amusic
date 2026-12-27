# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Load an iTunes Library.xml into DuckDB, with every field iTunes exports.

    uv run prototype/itunes.py "data/iTunes Library.xml" data/itunes.duckdb

Replaces the database. Fails on a field it doesn't know, rather than dropping it.
"""
import json, os, plistlib, struct, sys, tempfile
from pathlib import Path

import duckdb

INT, STR, TIME, BOOL = "BIGINT", "VARCHAR", "TIMESTAMP", "BOOLEAN"
SONG = {
    "Name": STR, "Artist": STR, "Album Artist": STR, "Composer": STR, "Album": STR, "Genre": STR, "Grouping": STR,
    "Work": STR, "Comments": STR, "Year": INT, "Release Date": TIME, "Disc Number": INT, "Disc Count": INT,
    "Track Number": INT, "Track Count": INT, "BPM": INT, "Compilation": BOOL, "Part Of Gapless Album": BOOL,
    "Sort Name": STR, "Sort Artist": STR, "Sort Album": STR, "Sort Album Artist": STR, "Sort Composer": STR, "Sort Series": STR,
    "Total Time": INT, "Date Added": TIME, "Date Modified": TIME,
    "Play Count": INT, "Play Date": INT, "Play Date UTC": TIME, "Skip Count": INT, "Skip Date": TIME, "Unplayed": BOOL,
    "Rating": INT, "Rating Computed": BOOL, "Album Rating": INT, "Album Rating Computed": BOOL,
    "Kind": STR, "Size": INT, "Bit Rate": INT, "Sample Rate": INT, "Volume Adjustment": INT, "Equalizer": STR, "Disabled": BOOL, "Artwork Count": INT, "Purchased": BOOL, "Protected": BOOL,
    "Has Video": BOOL, "Movie": BOOL, "Music Video": BOOL, "Podcast": BOOL, "TV Show": BOOL,
    "Series": STR, "Season": INT, "Episode": STR, "Episode Order": INT, "Content Rating": STR,
    "Track ID": INT, "Track Type": STR, "File Type": INT, "File Folder Count": INT, "Library Folder Count": INT, "Location": STR}
PLAYLIST = {
    "Name": STR, "Folder": BOOL, "Smart Info": "BLOB", "Smart Criteria": "BLOB", "Playlist ID": INT, "Distinguished Kind": INT,
    "Master": BOOL, "Visible": BOOL, "All Items": BOOL, "Music": BOOL, "Movies": BOOL, "TV Shows": BOOL, "Podcasts": BOOL,
    "Audiobooks": BOOL, "Purchased Music": BOOL}
VISIBLE_BY_DEFAULT = "Visible"  # the one flag that is only written when false

# Smart playlist rules. The format is undocumented; anything unrecognised is shown as is.
FIELDS = {
    2: "name", 3: "album", 4: "artist", 5: "bit_rate", 6: "sample_rate", 7: "year", 8: "genre", 9: "kind", 10: "date_modified",
    11: "track_number", 12: "size", 13: "total_time", 14: "comments", 16: "date_added", 18: "composer", 22: "play_count",
    23: "play_date", 24: "disc_number", 25: "rating", 29: "checked", 31: "compilation", 35: "bpm", 39: "grouping", 40: "playlist",
    41: "purchased", 60: "media_kind", 68: "skip_count", 69: "skip_date", 71: "album_artist", 133: "download_state"}
STRING_OPS = {1: "is", 2: "contains", 4: "starts with", 8: "ends with"}
NUMBER_OPS = {1: "is", 0x10: "is over", 0x40: "is under", 0x100: "is between", 0x200: "is in the last", 0x400: "has bits"}


def rules(blob):
    """("all" or "any", rules): each rule is (field, negated, op, value), or another such pair."""
    assert blob[:4] == b"SLst", blob[:4]
    count, any_ = struct.unpack(">II", blob[8:16])
    out, at = [], 136
    for _ in range(count):
        field, flags, op, size = *struct.unpack(">IHH", blob[at:at + 8]), struct.unpack(">I", blob[at + 52:at + 56])[0]
        data, at = blob[at + 56:at + 56 + size], at + 56 + size
        if data[:4] == b"SLst":
            out.append(rules(data))
        elif flags & 0x100:
            out.append((FIELDS.get(field, f"field {field}"), bool(flags & 0x200), STRING_OPS.get(op, f"op {op}"), data.decode("utf-16-be")))
        else:
            a, b = struct.unpack(">Q", data[:8])[0], struct.unpack(">Q", data[24:32])[0]
            value = f"{a:016X}" if field == 40 else (a, b) if op == 0x100 else a
            out.append((FIELDS.get(field, f"field {field}"), bool(flags & 0x200), NUMBER_OPS.get(op, f"op {op}"), value))
    assert at == len(blob), "bytes left over"
    return "any" if any_ else "all", out


def show(rule, playlists):
    if len(rule) == 2:
        return "(" + {"all": " AND ", "any": " OR "}[rule[0]].join(show(r, playlists) for r in rule[1]) + ")"
    field, no, op, value = rule
    return f"{field} {'NOT ' if no else ''}{op} {json.dumps(playlists.get(value, value) if field == 'playlist' else value, ensure_ascii=False)}"


def snake(key):
    return key.lower().replace(" ", "_")


def convert(item, columns, skip):
    if unknown := item.keys() - columns.keys() - skip:
        raise SystemExit(f"unknown fields: {unknown}")
    def value(key, type):
        v = item.get(key)
        if type == BOOL:
            return (key == VISIBLE_BY_DEFAULT) if v is None else v
        return v.hex() if type == "BLOB" and v is not None else v.isoformat() if type == TIME and v is not None else v
    return {snake(k): value(k, t) for k, t in columns.items()}


def main(xml, out):
    library = plistlib.loads(Path(xml).read_bytes())
    songs, albums, playlists, items = [], {}, [], []

    for t in library["Tracks"].values():
        # iTunes exports no album ids. It groups by title and album artist, or else artist, unless it's a compilation.
        album = None
        if "Album" in t:
            artist = t.get("Album Artist") or (None if t.get("Compilation") else t.get("Artist"))
            key = t["Album"], artist, bool(t.get("Compilation"))
            album = albums.setdefault(key, len(albums) + 1)
        songs.append({"id": t["Persistent ID"], "album_id": album} | convert(t, SONG, {"Persistent ID"}))

    song_id = {t["Track ID"]: t["Persistent ID"] for t in library["Tracks"].values()}
    names = {p["Playlist Persistent ID"]: p["Name"] for p in library["Playlists"]}
    for i, p in enumerate(library["Playlists"], 1):
        id = p["Playlist Persistent ID"]
        rule = show(rules(p["Smart Criteria"]), names) if "Smart Criteria" in p else None
        playlists.append({"id": id, "parent_id": p.get("Parent Persistent ID"), "position": i, "smart_rule": rule} |
                         convert(p, PLAYLIST, {"Playlist Persistent ID", "Parent Persistent ID", "Playlist Items"}))
        items += [{"playlist_id": id, "position": n, "song_id": song_id[x["Track ID"]]} for n, x in enumerate(p.get("Playlist Items", []), 1)]

    info = [{snake(k): str(v) for k, v in library.items() if k not in ("Tracks", "Playlists")}]
    tables = {
        "library": (info, {k: STR for k in info[0]}, ""),
        "album": ([{"id": id, "name": n, "artist": a, "compilation": c} for (n, a, c), id in albums.items()],
                  {"id": INT, "name": STR, "artist": STR, "compilation": BOOL}, "PRIMARY KEY (id)"),
        "song": (songs, {"id": STR, "album_id": INT} | {snake(k): t for k, t in SONG.items()}, "PRIMARY KEY (id)"),
        "playlist": (playlists, {"id": STR, "parent_id": STR, "position": INT, "smart_rule": STR} |
                     {snake(k): t for k, t in PLAYLIST.items()}, "PRIMARY KEY (id)"),
        "playlist_track": (items, {"playlist_id": STR, "position": INT, "song_id": STR}, "PRIMARY KEY (playlist_id, position)")}

    new = Path(out + ".new")
    new.unlink(missing_ok=True)
    with duckdb.connect(str(new)) as db, tempfile.TemporaryDirectory() as tmp:
        for name, (rows, columns, key) in tables.items():
            file = Path(tmp, f"{name}.json")
            with file.open("w") as f:
                f.writelines(json.dumps(r) + "\n" for r in rows)
            db.execute(f"CREATE TABLE {name} ({', '.join([f'{c} {t}' for c, t in columns.items()] + [key] * bool(key))})")
            read = {c: STR if t == "BLOB" else t for c, t in columns.items()}
            select = ", ".join(f"from_hex({c})" if t == "BLOB" else c for c, t in columns.items())
            db.execute(f"INSERT INTO {name} SELECT {select} FROM read_json(?, format = 'newline_delimited', columns = {read})", [str(file)])
            print(f"{db.execute(f'SELECT count(*) FROM {name}').fetchone()[0]:7,} {name}")
        for column, comment in {
            "song.total_time": "milliseconds", "song.location": "URL-encoded path as iTunes had it", "song.play_date": "raw; use play_date_utc",
            "album.id": "made up on import: not stable between imports", "playlist.position": "order in the export",
            "playlist.smart_rule": "decoded from smart_criteria", "playlist_track.position": "order in the export, from 1"}.items():
            db.execute(f"COMMENT ON COLUMN {column} IS '{comment}'")
    os.replace(new, out)


if __name__ == "__main__":
    main(*sys.argv[1:])
