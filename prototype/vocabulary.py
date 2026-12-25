"""The attributes and tags every library starts with. Users add their own.

    python3 prototype/vocabulary.py FILE        make a new, empty library with them in it
"""
import secrets, sqlite3, sys, time
from pathlib import Path

ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"

# name, applies to, kind, kinds of tag it takes, single
ATTRS = (
    ("composer", "cmp", "tag", "person,group", 0),
    ("arranger", "cmp", "tag", "person,group", 0),
    ("librettist", "cmp", "tag", "person,group", 0),   # whoever wrote the words
    ("composed", "cmp", "date", None, 1),
    ("nickname", "cmp", "text", None, 0),            # Emperor Quartet
    ("opus_no", "cmp", "text", None, 0),             # 73, 76/3
    ("catalog_no", "cmp", "text", None, 0),          # RV 269, K. 387
    ("conductor", "rec", "tag", "person,group", 0),
    ("soloist", "rec", "tag", "person,group", 0),
    ("recorded", "rec", "date", None, 1),
    ("artist", "rel", "tag", "person,group", 0),     # whose album it is
    ("released", "rel", "date", None, 1),
    ("mbid", "cmp,trk,rel,tag", "text", None, 1),    # what it is in MusicBrainz: a work, recording, release or artist
    ("born", "tag", "date", None, 1),
)

# kind: {name: what it implies}. An implied tag comes earlier, as (kind, name).
CLASSICAL, SONG = ("genre", "classical"), ("type", "song")
TAGS = {
    None: dict.fromkeys((
        "major", "minor", "live", "alternate take", "commentary", "excerpt", "christmas", "traditional",
        "album", "single", "EP", "compilation", "needs review"), ()),
    "genre": dict.fromkeys(("classical", "jazz", "pop", "rock"), ()),
    "period": {
        "medieval": (), "renaissance": (), "baroque": (), "classical": (), "romantic": (),
        "late romantic": [("period", "romantic")], "modern": (),
    },
    "type": {
        **dict.fromkeys(("concerto", "song", "overture", "prelude", "suite", "rhapsody", "march", "variations",
                         "cycle", "film score"), ()),
        **dict.fromkeys((
            "symphony", "opera", "sonata", "quartet", "sextet", "trio sonata", "cantata", "oratorio", "mass", "motet",
            "fugue", "toccata", "chorale", "scherzo", "nocturne", "étude", "symphonic poem", "ballet", "invention"), [CLASSICAL]),
        "string quartet": [("type", "quartet")],
        "string sextet": [("type", "sextet")],
        "song cycle": [("type", "cycle")],
        "requiem": [("type", "mass")],
        "lied": [SONG, CLASSICAL],
    },
    "key": {f"{key} {mode}": [(None, mode)] for mode, keys in (
        ("major", "C G D A E B F-sharp C-sharp F B-flat E-flat A-flat D-flat G-flat C-flat"),
        ("minor", "A E B F-sharp C-sharp G-sharp D-sharp A-sharp D G C F B-flat E-flat A-flat")) for key in keys.split()},
    "instrument": dict.fromkeys((
        "voice", "choir", "orchestra", "piano", "organ", "harpsichord", "violin", "viola", "cello", "double bass", "flute",
        "oboe", "clarinet", "bassoon", "horn", "trumpet", "trombone", "saxophone", "guitar", "harp", "drums"), ()),
}


def base62(n):
    out = ""
    for _ in range(8):
        n, r = divmod(n, 62)
        out = ALPHABET[r] + out
    return out


def new_id(kind):
    return f"{kind}_{base62(time.time_ns() // 10**6)}{base62(secrets.randbelow(62**8))}"


def load(db):
    """Add them all. Returns the id of each: attrs by name, tags by (kind, name)."""
    ids = {}
    for name, applies_to, kind, tag_kinds, single in ATTRS:
        ids[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, kind, tag_kinds, single) VALUES (?, ?, ?, ?, ?, ?)",
                   (ids[name], name, applies_to, kind, tag_kinds, single))
    for kind, tags in TAGS.items():
        for name, implies in tags.items():
            ids[kind, name] = new_id("tag")
            db.execute("INSERT INTO tag(id, kind, name) VALUES (?, ?, ?)", (ids[kind, name], kind, name))
            db.executemany("INSERT INTO tag_implies VALUES (?, ?)", [(ids[kind, name], ids[x]) for x in implies])
    return ids


if __name__ == "__main__":
    if len(sys.argv) != 2 or Path(sys.argv[1]).exists():
        sys.exit("usage: python3 prototype/vocabulary.py FILE, where FILE doesn't exist yet")
    db = sqlite3.connect(sys.argv[1])
    db.execute("PRAGMA foreign_keys = ON")
    db.executescript((Path(__file__).parent / "schema.sql").read_text())
    ids = load(db)
    db.commit()
    print(f"{len(ATTRS)} attributes and {len(ids) - len(ATTRS)} tags in {sys.argv[1]}")
