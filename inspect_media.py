# /// script
# requires-python = ">=3.10"
# dependencies = ["blake3"]
# ///
"""Print what a media file says about itself, as JSON. The keys are columns of track and
track_probe in schema.sql.

    uv run inspect_media.py [--hash] [--chromaprint] FILE

FFmpeg does the work: brew install ffmpeg chromaprint
"""
import argparse, json, os, re, subprocess, sys

from blake3 import blake3

CDDB = "UFIDhttp://www.cddb.com/id3/taginfo"


def run(*command):
    """What a command prints, or None if it fails. It says why on stderr."""
    done = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
    return done.stdout if done.returncode == 0 else None


def probe(path):
    """Everything ffprobe knows. Without -export_all, it leaves out MP4 tags it has no name for."""
    out = run("ffprobe", "-v", "error", "-export_all", "1", "-show_format", "-show_streams", "-show_chapters",
              "-of", "json", f"file:{path}")
    return json.loads(out) if out else sys.exit(f"ffprobe can't read {path}")


def ids(probed):
    """The ids that have columns of their own."""
    tags = {}
    for part in (*probed["streams"], probed["format"]):
        tags |= part.get("tags", {})
    cddb = tags.get(CDDB + ".html") or tags.get(CDDB + "1.html")
    if cddb and not cddb.isascii():  # iTunes wrote some of these as ASCII misread as UTF-16
        cddb = cddb.encode("utf-16-le").decode("ascii", "replace")
    isrc = re.search(r"isrc:(\w{12})", tags.get("xid ", ""))
    return {
        "cddb_id": cddb,
        "itunes_store_id": int(tags["cnID"]) if "cnID" in tags else None,
        "isrc": isrc[1] if isrc else tags.get("TSRC") or tags.get("ISRC"),
    }


def hash_file(path):
    with open(path, "rb") as f:
        return hash_stream(f)


def hash_audio(path):
    """Of the compressed packets of the first audio stream, one after another."""
    command = ("ffmpeg", "-v", "error", "-i", f"file:{path}", "-map", "0:a:0", "-c", "copy", "-f", "data", "-")
    with subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE) as p:
        out = hash_stream(p.stdout)
    return out if p.returncode == 0 else None


def hash_stream(f):
    h = blake3()
    while data := f.read(1 << 20):
        h.update(data)
    return h.hexdigest()


def chromaprint(path):
    out = run("fpcalc", "-json", "-length", "120", path)
    return json.loads(out)["fingerprint"] if out else None


def inspect(path, hash=False, fingerprint=False):
    probed = probe(path)
    seconds = probed["format"].get("duration")
    return {
        "mtime": os.stat(path).st_mtime_ns,
        "duration_ms": round(float(seconds) * 1000) if seconds else None,
        "blake3": hash_file(path) if hash else None,
        "audio_blake3": hash_audio(path) if hash else None,
        "chromaprint": chromaprint(path) if fingerprint else None,
        **ids(probed),
        "probe": probed,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Print what a media file says about itself, as JSON.")
    parser.add_argument("file")
    parser.add_argument("--hash", action="store_true", help="hash the whole file, and its audio alone")
    parser.add_argument("--chromaprint", action="store_true", help="fingerprint the first two minutes")
    args = parser.parse_args()
    if not os.path.isfile(args.file):
        sys.exit(f"not a file: {args.file}")
    try:
        out = inspect(os.path.abspath(args.file), args.hash, args.chromaprint)
    except FileNotFoundError as e:
        sys.exit(f"{e.filename} not found: brew install ffmpeg chromaprint")
    print(json.dumps(out, ensure_ascii=False, indent=2))
