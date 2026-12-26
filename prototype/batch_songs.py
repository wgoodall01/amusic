# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2"]
# ///
"""Write down which songs a batch is about, one JSON object per line, for whoever writes the batch.

    uv run prototype/batch_songs.py NAME WHERE        writes data/batches/NAME.songs.jsonl

WHERE is SQL about a song s, its album a and its picks x.pick, e.g. "s.composer = 'Messiaen'".
"""
import json, sys, unicodedata
from pathlib import Path
from urllib.parse import unquote

import duckdb

HERE = Path(__file__).parent


def main(name, where):
    db = duckdb.connect(str(HERE.parent / "data/itunes.duckdb"), read_only=True)
    rows = db.execute(f"""SELECT s.id AS song, a.name AS album, s.disc_number AS disc, s.track_number AS track, s.name, s.artist,
            s.album_artist, s.composer, s.year, s.genre, s.grouping, s.work, s.comments, s.total_time AS ms, s.location AS path
        FROM song s LEFT JOIN album a ON a.id = s.album_id
        WHERE s.id IN (SELECT s.id FROM song s LEFT JOIN album a ON a.id = s.album_id JOIN subset x ON x.song_id = s.id WHERE {where})
        ORDER BY a.name, s.album_id, disc NULLS FIRST, track, s.name""")
    names, out = [d[0] for d in rows.description], HERE.parent / f"data/batches/{name}.songs.jsonl"
    songs = [{k: v for k, v in zip(names, row) if v is not None} for row in rows.fetchall()]
    for song in songs:  # file://localhost/Y:/AJGiTunes/iTunes%20Music/... is iTunes Music/... under the media root
        song["path"] = unicodedata.normalize("NFC", unquote(song["path"]).split("/AJGiTunes/", 1)[1])
    out.parent.mkdir(exist_ok=True)
    out.write_text("".join(json.dumps(song, ensure_ascii=False) + "\n" for song in songs))
    print(f"{len(songs)} songs in {out}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
