# /// script
# requires-python = ">=3.10"
# dependencies = ["duckdb==1.5.2", "mutagen"]
# ///
"""Read what the files say about the CD they came from, for identify.sql.

    uv run prototype/scan_media.py MEDIA OUT.parquet

A CD is cut into sectors, 75 to the second and 588 samples each. iTunes writes down how many samples a
track had before it was compressed, so that it can play without gaps, and that is the track's exact length on
the CD. With every track of a CD that makes its table of contents, which names it as well as a barcode does.
"""
import json, re, sys, tempfile, unicodedata
from multiprocessing import Pool
from pathlib import Path

ITUNES = "----:com.apple.iTunes:"


def text(value):
    value = value[0] if isinstance(value, list) and value else None if isinstance(value, list) else value
    return (bytes(value).decode("utf8", "replace") if isinstance(value, bytes) else str(value)).strip() or None


def read(args):
    root, file = args
    from mutagen import File
    out = {"path": unicodedata.normalize("NFC", str(file.relative_to(root)))}
    try:
        media = File(file)
        tags = media.tags or {}
    except Exception as e:
        return out | {"error": type(e).__name__}
    number = lambda *names: next((int(x) for x in re.findall(r"\d+", get(*names) or "")), None) or None
    get = lambda *names: next((text(tags[n]) for n in names if n in tags), None)
    samples = round(media.info.length * media.info.sample_rate) if media.info.sample_rate == 44100 else None
    gapless = (get(ITUNES + "iTunSMPB") or "").split()
    whole = int(gapless[3], 16) if len(gapless) > 3 else None
    if whole and whole % 588 == 0:
        sectors, exact = whole // 588, True
    elif samples and getattr(media.info, "codec", "") == "alac":
        sectors, exact = round(samples / 588), samples % 588 == 0
    else:       # AAC adds about 1.6 blocks of 1024 samples, so this can be three sectors off
        sectors, exact = round((samples - 1638) / 588) if samples else None, False
    # As exact as the file lets us be. Off a CD it's always whole sectors, but a download can be of any length
    length = whole or (samples if not exact and Path(file).suffix.lower() in (".wav", ".aif", ".aiff", ".flac") else sectors and sectors * 588)
    toc = [int(x) for x in (get(ITUNES + "iTunes_CDDB_1") or "").split("+")[1:]]      # its end, how many tracks, and where each starts
    cddb = get(ITUNES + "iTunes_CDDB_IDs")
    isrc = re.search(r"isrc:(\w{12})", get("xid ", "xid") or "")
    return out | {
        "samples": length, "sectors": sectors, "exact": exact, "ms": round(media.info.length * 1000), "toc": toc[2:] + toc[:1] if len(toc) > 2 else None,
        "toc_track": number(ITUNES + "iTunes_CDDB_TrackNumber"),
        "cddb": cddb, "cd": cddb if cddb and re.fullmatch(r"\d+\+[0-9A-F]{32}\+\d+", cddb) else None,
        "cd_tracks": toc[1] if len(toc) > 2 else int(cddb.split("+")[0]) if cddb else None,
        "isrc": isrc[1] if isrc else get("TSRC"), "store_id": number("cnID"), "store_album": number("plID"),
        "disc": number("disk", "TPOS"), "track": number("trkn", "TRCK"),
    }


if __name__ == "__main__":
    root, out = Path(sys.argv[1]), Path(sys.argv[2])
    files = [f for f in root.rglob("*") if f.suffix.lower() in (".m4a", ".mp3", ".m4p", ".aif", ".aiff", ".wav", ".aac", ".flac") and not f.name.startswith("._")]
    with Pool(8) as pool:
        rows = pool.map(read, [(root, f) for f in files], chunksize=50)
    import duckdb
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl") as f:
        f.writelines(json.dumps(row) + "\n" for row in rows)
        f.flush()
        duckdb.execute(f"COPY (SELECT * FROM read_json('{f.name}', sample_size = -1)) TO '{out}'")
    print(f"{len(rows)} files, {sum(bool(r.get('sectors')) for r in rows)} with a length, {sum(bool(r.get('exact')) for r in rows)} of them exact, {sum('error' in r for r in rows)} unreadable")
