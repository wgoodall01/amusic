"""The attributes and tags every library starts with. Users add their own.

    python3 prototype/vocabulary.py FILE        make a new, empty library with them in it
"""
import secrets, sqlite3, sys, time
from pathlib import Path

ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"

# name, applies to, kind, kinds of tag it takes, single, inheritable
ATTRS = (
    ("composer", "wrk", "tag", "person,group", 0, 1),
    ("arranger", "wrk", "tag", "person,group", 0, 1),
    ("librettist", "wrk", "tag", "person,group", 0, 1),   # whoever wrote the words
    ("composed", "wrk", "date", None, 1, 1),
    ("nickname", "wrk", "text", None, 0, 0),            # Emperor Quartet
    ("opus_no", "wrk", "text", None, 0, 0),             # 73, 76/3
    ("catalog_no", "wrk", "text", None, 0, 0),          # RV 269, K. 387
    ("conductor", "rec", "tag", "person,group", 0, 1),
    ("soloist", "rec", "tag", "person,group", 0, 1),
    ("vocalist", "rec", "tag", "person,group", 0, 1),
    ("performer", "rec", "tag", "person,group", 0, 1),  # whoever else plays: an orchestra, a band, a producer
    ("recorded", "rec", "date", None, 1, 1),
    ("album_artist", "rec", "tag", "person,group", 0, 0),     # whose album it is. None if it's by various artists
    ("released", "rec", "date", None, 1, 1),
    ("mbid", "wrk,rec,tag", "text", None, 1, 0),  # what it is in MusicBrainz: a work, release, recording or artist
    ("mb_release", "rec", "text", None, 1, 0),  # for a single that is one track, whose mbid is the recording's
    ("born", "tag", "date", None, 1, 0),
)

# kind: {name: what it implies}. An implied tag comes earlier, as (kind, name).
CLASSICAL, SONG = ("genre", "Classical"), ("type", "Song")
TAGS = {
    None: dict.fromkeys((
        "Major", "Minor", "Commentary", "Excerpt", "Christmas", "Traditional", "Completion",
        "Album", "Single", "EP", "Compilation", "Needs Review"), ()),
    "genre": dict.fromkeys(("Classical", "Jazz", "Pop", "Rock"), ()),
    "period": {
        "Medieval": (), "Renaissance": (), "Baroque": (), "Classical": (), "Romantic": (),
        "Late Romantic": [("period", "Romantic")], "Modern": (),
    },
    "type": {
        **dict.fromkeys(("Concerto", "Song", "Overture", "Prelude", "Suite", "Rhapsody", "March", "Variations",
                         "Cycle", "Film Score"), ()),
        **dict.fromkeys((
            "Symphony", "Opera", "Sonata", "Quartet", "Sextet", "Trio Sonata", "Cantata", "Oratorio", "Mass", "Motet",
            "Fugue", "Toccata", "Chorale", "Scherzo", "Nocturne", "Étude", "Symphonic Poem", "Ballet", "Invention"), [CLASSICAL]),
        "String Quartet": [("type", "Quartet")],
        "String Sextet": [("type", "Sextet")],
        "Song Cycle": [("type", "Cycle")],
        "Requiem": [("type", "Mass")],
        "Lied": [SONG, CLASSICAL],
    },
    "key": {f"{key} {mode}": [(None, mode)] for mode, keys in (
        ("Major", "C G D A E B F-sharp C-sharp F B-flat E-flat A-flat D-flat G-flat C-flat"),
        ("Minor", "A E B F-sharp C-sharp G-sharp D-sharp A-sharp D G C F B-flat E-flat A-flat")) for key in keys.split()},
    # How a recording differs from the usual one of a work
    "variant": dict.fromkeys(("Live", "Standard", "Alternate Take", "Remix", "Instrumental", "Radio Edit", "Extended", "Acoustic", "Cover"), ()),
    "instrument": dict.fromkeys((
        "Voice", "Choir", "Orchestra", "Piano", "Organ", "Harpsichord", "Violin", "Viola", "Cello", "Double Bass", "Flute",
        "Oboe", "Clarinet", "Bassoon", "Horn", "Trumpet", "Trombone", "Saxophone", "Guitar", "Harp", "Drums"), ()),
}

# Says something about the thing itself, not about the music inside it. The rest is inherited.
NOT_INHERITED = {"Major", "Minor", "Album", "Single", "EP", "Compilation", "Needs Review"}


def inheritable(kind, name):
    return int(kind not in ("type", "key") and not (kind is None and name in NOT_INHERITED))


SMALL = {"a", "and", "for", "in", "of", "the", "with"}


def titled(name):
    """How to write a tag, unless it's a person or a group: "string quartet" is String Quartet."""
    words = name.split()
    return " ".join(w if i and w in SMALL else w[0].upper() + w[1:] for i, w in enumerate(words))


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
    for name, applies_to, kind, tag_kinds, single, down in ATTRS:
        ids[name] = new_id("atr")
        db.execute("INSERT INTO attr(id, name, applies_to, kind, tag_kinds, single, inheritable) VALUES (?, ?, ?, ?, ?, ?, ?)",
                   (ids[name], name, applies_to, kind, tag_kinds, single, down))
    for kind, tags in TAGS.items():
        for name, implies in tags.items():
            ids[kind, name] = new_id("tag")
            db.execute("INSERT INTO tag(id, kind, name, inheritable) VALUES (?, ?, ?, ?)", (ids[kind, name], kind, name, inheritable(kind, name)))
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
