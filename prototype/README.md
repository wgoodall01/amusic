# The design of amusic

A music library built around **works and recordings**, not albums.

Most music software treats the album as the unit and the track as the atom.
Classical music has neither: a symphony has movements, an opera has acts and
scenes, and the same work exists in many recordings, each worth having. This
is a library that knows that. It is meant for up to about 100,000 tracks, 500
composers and 10,000 artists.

It has two layers:

- **Metadata**: facts about the music, with little opinion. This is
  [`schema.sql`](schema.sql).
- **Queries**: finds music, puts it in a sensible order, and flattens it into a
  list of tracks for a player. The opinions live here.

The [app](../README.md) has the same tables, but not these queries yet. This folder has the design, the
schema, and prototype scripts in Python:

| | |
|---|---|
| [`vocabulary.py`](vocabulary.py) | The tags and attributes a new library starts with. Makes an empty library. |
| [`query.py`](query.py) | Turns a query into SQL, and what it finds into a list of tracks. |
| [`inspect_media.py`](inspect_media.py) | Prints what one media file says about itself, with its hashes and fingerprint. |
| [`itunes.py`](itunes.py) | Loads an `iTunes Library.xml` into DuckDB, with every field and playlist. |
| [`subset.sql`](subset.sql) | Picks the 4,770 songs in it that we design the tags against. |
| [`batch_songs.py`](batch_songs.py) | Writes down which of those songs a batch is about. |
| [`describe.py`](describe.py), [`batches.sql`](batches.sql) | Plans who describes which songs, and has 16 agents at a time do it. |
| [`merge_batches.py`](merge_batches.py) | Makes one batch of theirs, with everything in it once. |
| [`import_batch.py`](import_batch.py), [`batch_yaml.py`](batch_yaml.py) | Checks a batch of metadata, and imports it. |
| [`import_media.py`](import_media.py) | Fills in the hashes, fingerprint, ids and ffprobe report of every file in the library. |
| [`to_library.py`](to_library.py) | Turns `library.db` into a library for the app, with the app's kind of ids. |
| [`musicbrainz.py`](musicbrainz.py), [`musicbrainz.sql`](musicbrainz.sql) | Loads a MusicBrainz dump into DuckDB, and adds views to ask it things. The [guide](../METADATA_GUIDE.md#asking-musicbrainz) describes them. |
| [`lookup.py`](lookup.py) | Finds what a song may be in there, for the pages that `describe.py` hands out. |
| [`mbids.py`](mbids.py) | Finds songs in MusicBrainz by the ids in their files. |
| [`mechanical.py`](mechanical.py), [`identify.sql`](identify.sql), [`mechanical.sql`](mechanical.sql) | Makes a whole library by rules alone: see [Without agents](#without-agents). |
| [`match.py`](match.py), [`fingerprint.sql`](fingerprint.sql), [`match.sql`](match.sql), [`match_check.sql`](match_check.sql) | Finds the MusicBrainz release of every CD, and how sure that is: see [Matching releases](#matching-releases). |
| [`scan_media.py`](scan_media.py) | Reads every file's exact length and the ids in it, for that. |
| [`bench.py`](bench.py) | Times queries on a fake library of 100,000 tracks, and checks every result. |
| [`test.py`](test.py), [`test_import.py`](test_import.py), [`test_merge.py`](test_merge.py), [`test_musicbrainz.py`](test_musicbrainz.py), [`test_mechanical.py`](test_mechanical.py), [`test_match.py`](test_match.py) | Test the schema, queries and vocabulary, the import, merging and file data, MusicBrainz, the rules, and matching releases. |

```sh
make test-prototype
python3 prototype/bench.py
python3 prototype/vocabulary.py data/library.db
python3 prototype/query.py data/library.db '{"v": 1, "where": ...}'
uv run prototype/inspect_media.py --hash --chromaprint song.m4a
uv run prototype/itunes.py "data/iTunes Library.xml" data/itunes.duckdb
duckdb data/itunes.duckdb < prototype/subset.sql
uv run prototype/batch_songs.py messiaen "s.composer = 'Messiaen'"
uv run prototype/musicbrainz.py mbdump.tar.bz2 data/musicbrainz.duckdb # 7 GB from metabrainz.org, about 15 minutes
uv run prototype/mbids.py data/batches/messiaen.songs.jsonl
uv run prototype/musicbrainz.py views data/musicbrainz.duckdb         # after a change to musicbrainz.sql: 10 seconds
uv run prototype/import_batch.py data/batches/messiaen                # a dry run. --yes imports it
uv run prototype/import_media.py                                      # after an import: 919 files take 40 s
uv run prototype/to_library.py data/library.db _data/app/library "My music"

# A whole library: describe, merge, import
uv run prototype/describe.py split data/batches/all.songs.jsonl data/runs/all
uv run prototype/describe.py run data/runs/all --workers 16            # needs the Codex CLI. Picks up where it stopped
uv run prototype/merge_batches.py data/runs/all data/runs/all-merged   # settle what it asks in data/runs/all/same.yaml
uv run prototype/import_batch.py data/runs/all-merged.yaml --songs data/runs/all-merged.songs.jsonl --yes

# Or by rules alone, in under a minute
uv run prototype/scan_media.py MEDIA data/mechanical/files.parquet
uv run prototype/mechanical.py data/mechanical.db                      # then import_media.py and to_library.py, as above

# Which release each CD is, and which ones an agent has to look at
uv run prototype/scan_media.py MEDIA data/tagging/files.parquet
uv run prototype/match.py data/tagging/tagging.db                      # 5 seconds, and 15 more the first time. --check tests it with made-up CDs
```

`data/` is not in git: it holds somebody's library.

# Metadata

## Music

| | |
|---|---|
| **work** | A piece of music, or a part of one. A tree: *Die Walküre* › Act I › Scene 3. One with no parent is a **whole work**, and any other is a **work part**. |
| **rec** | Something recorded: an album, a set, a part of one, or a single track. A tree too: *Revolver* › *Taxman*. |
| **asset** | One media file. |
| **rec_work** | Which works a track plays, in order. |

A **track** is a rec with an asset. It's always a leaf, and has exactly one file. It can also be at the
top, if it's a song that belongs to nothing. Several tracks can share an asset.

**The tree of recs follows who played, not what.** The work already knows how the music is divided. An opera is one rec
with 51 tracks, and has no recs for its acts. Add a level only if there's something to say about it: other performers,
another date, a second take, or an album within a box. Discs aren't a level.

It doesn't matter whether a rec was ever sold. It's whatever belongs together, and *Album* is a tag.

One file normally plays one work. If it plays several, we record which and in
what order, but not where each begins. If one work runs over several files,
those tracks all point to it. A track only ever points to a work without parts, so a whole symphony
on one file points to each movement. Applause and commentary point to nothing.

**A performance of a work is all the tracks with the same parent that play some of it.** It's worked out and not
stored, and so is its name: "Georg Solti / Chicago Symphony Orchestra, 1970". So two performances of
one work on one album need a part each.

A song that is on several albums has a track on each. They meet in the work, and in the asset if it's the same file.
Fourteen editions of *1989* are fourteen recs, whose tracks share most of their assets; the
re-recorded *Taylor's Version* has tracks with other assets that play the same works.

## Tags and attributes

Everything else we know is a **tagging**: a node, an optional attribute, and a
value. A node is a work, rec or tag.

| node | attribute | value |
|---|---|---|
| Symphony No. 5 | | *Symphony* |
| Symphony No. 5 | | *Late Romantic* |
| Symphony No. 5 | composer | *Gustav Mahler* |
| Symphony No. 5 | composed | 1902 |
| Trauermarsch | | *C-sharp Minor* |
| Mahler: Symphony No. 5 | performer | *Chicago Symphony Orchestra* |
| Mahler: Symphony No. 5 | conductor | *Georg Solti* |
| Mahler: Symphony No. 5 | recorded | 1970-03 |
| 1989 (Deluxe) | | *Album* |
| 1989 (Deluxe) | album_artist | *Taylor Swift* |
| 1989 (Deluxe) | released | 2014-10-27 |
| *Gustav Mahler* | born | 1860-07-07 |

### Tags

A **tag** (in italics) is what is said. Its **kind** says what the tag itself is:

| kind | |
|---|---|
| person, group | *Georg Solti*, *Berlin Philharmonic* |
| genre | *Classical*, *Jazz*, *Pop*, *Rock* |
| type | *Symphony*, *Concerto*, *Opera*, *Song* |
| period | *Baroque*, *Classical*, *Late Romantic* |
| key | *C-sharp Minor* |
| instrument | *Piano*, *Orchestra* |
| variant | how a recording differs from the usual one of a work: *Live*, *Remix*, *Cover* |
| none | everything else: *Commentary*, *Christmas*, *Traditional*, *Minor* |

Names are in title case: *String Quartet*, *Late Romantic*, *D Major*, *F-sharp Minor*. Only people and groups
are written as they write themselves, such as *eden ahbez*. `titled` in `vocabulary.py` does this.

Names are unique within a kind, so *Classical* can be both a genre and a period.

**A tag can imply others**, in `tag_implies`, and that chains. *Symphony* implies the
genre *Classical*, *C-sharp Minor* implies *Minor*, and *Late Romantic* implies *Romantic*.
A search for *Classical* finds every symphony. *Concerto* implies no genre: Stravinsky
wrote one for a jazz band.

This is worked out when queried; only the most specific tag is stored. Tagging a
symphony *Classical* as well is refused, and tagging something *Symphony* replaces a
*Classical* already there, note and all.

**A tag on a tag is only about that tag.** Tag *Gustav Mahler* as *Austrian*, and his
symphonies are not. Nothing but `tag_implies` carries over.

### Attributes

An **attribute** says in what capacity a tag is said, or what a value means. Use one only
where it adds something: the same person can be a composer or a conductor, but *Baroque*
can only be a period, so it needs none.

| attribute | on | value |
|---|---|---|
| composer, arranger, librettist | work | person or group |
| composed | work | date |
| nickname | work | text: `Emperor Quartet` |
| opus_no | work | text: `73`, `76/3` |
| catalog_no | work | text: `RV 269`, `K. 387` |
| conductor, vocalist | rec | person or group |
| soloist | rec | person or group: out in front, but not singing |
| performer | rec | person or group: whoever else it is by, such as an orchestra, a band or a producer |
| recorded | rec | date |
| album_artist | rec | person or group: whose record it is. None if it's by various artists |
| released | rec | date |
| born | tag | date |
| mbid | work, rec, tag | text: its id in [MusicBrainz](#musicbrainz) |

Each declares which nodes it applies to, whether its value is a tag, text, a number or a
date, which kinds of tag it takes, whether a node can have more than one, and whether it is
[inheritable](#what-is-inherited).

**A date** is `1970`, `1970-03` or `1970-03-26`: leave off what you don't know. As text these
sort in order, and a vaguer date comes before the days within it.

**A tagging can have a `note`**, for people to read: why a date was changed, or why
something needs review. It is too fine a thing to guess at: an agent writes one only from a source. Queries ignore it. Nearly all are empty.

### What is inherited

Say a thing on the highest work or rec where it's true of all that's below, and don't repeat it further down.
The composer is on the symphony, and holds for its movements. The orchestra is on the album, and holds
for its tracks. Not everything does: a movement of a symphony isn't a symphony, and a track on a compilation
isn't a compilation. So every tag and every attribute is `inheritable`, or not:

| | inheritable: about the music inside | not: about this thing itself |
|---|---|---|
| attributes | composer, librettist, arranger, conductor, soloist, vocalist, performer, recorded, composed, released | album_artist, nickname, opus_no, catalog_no, mbid |
| tags | people, groups, genres, periods, instruments, variants, christmas | types, keys, major, minor, album, single, EP, compilation, needs review |

- For a tag in an attribute, or a value, only the attribute's flag counts. If it isn't inheritable, what's inside gets
  nothing, not even the plain tag.
- For a tag without an attribute, the tag's flag counts.
- Of an attribute with a single value, such as `recorded`, the closest one counts. All others add up.
- **What is inherited is never stored**, so each part of the app can choose what to do with it. The page of a
  tag lists only what has it directly.
- A work's tags don't go to the recs that play it, nor the other way.

## Ids

`wrk_0VefX9kArbg1hm1w`: 20 characters, a type and then base62.

| part | size | |
|---|---|---|
| type | 3 letters and `_` | `wrk` `rec` `ast` `tag` `atr` `ply` |
| time | 8 characters | Unix milliseconds, zero-padded. Lasts for 6,900 years. |
| random | 8 characters | 47.6 bits, from a secure source |

The alphabet is `0-9A-Za-z`, in that order, so ids sort by creation time to the
millisecond. They are case-sensitive: don't use them as file names on a Mac.

## Files

An asset's `path` is relative to the **media root**, a folder set in the configuration.
With a root of `/Volumes/Music/AJGiTunes/`, a path is `iTunes Music/Music/Solti/...`.
Moving the library means changing the root, not the database.

- The separator is `/`, and only `/`: the service only runs on Unix.
- A path never starts with `/`.
- A path is stored in Unicode **NFC**, whatever form the disk uses. Convert it on the
  way in.

**Finding a file.** `Dvořák` can be spelled with one character for `ř` (NFC), or with an
`r` and a combining accent (NFD). They look the same but are different bytes, and storage
does as it pleases with them: some keeps what it is given, some converts it, some treats
both as the same name. Users can't see this, so it is ours to handle. Open the stored
path first. If it isn't found (`ENOENT`), look for the other spellings, one folder or
file name at a time, since a path on disk can mix them. Never rename the user's files.

**Two hashes**, both BLAKE3, 32 bytes. They need the whole file, so they can come later:
`NULL` means not hashed yet.

| | covers | changes when |
|---|---|---|
| `blake3` | the whole file | anything does |
| `audio_blake3` | the compressed audio, without tags or artwork | the audio does |

If only `blake3` has changed, somebody edited the tags. If both have, the audio is
damaged or replaced. If the paths stop making sense, or the user rearranges things, hash
what is there and match on `audio_blake3`. Two assets can share a hash, if the library
holds two copies. Converting a file to another format changes both.

**`mtime`** says which files to look at again. If it hasn't changed, assume the file hasn't.
If it has, hash the file to find out what did.

**`asset_probe`** holds everything `ffprobe` reports, as JSONB: codec, sample rate, length and
so on, for playback, and every tag in the file. Run it with `-export_all 1`, or it leaves out
the MP4 tags it has no name for. It is kept whole, personal details and all, since a library
is private to whoever owns the files.

**`chromaprint`** is a fingerprint of how the first two minutes sound, to look up the
recording in AcoustID. Unlike the hashes, it survives a change of format. It can come later
too.

**`cddb_id`, `itunes_store_id` and `isrc`** are copied from the file if it has them, to
look things up with. Most files don't, so don't rely on them to tell files apart. In an MP4
file, `ffprobe` calls the last two `cnID` and `xid `, which reads `Universal:isrc:USMC14704375`.

Copy-protected files can be hashed and probed, but not fingerprinted or played.

## Conventions

- An album of twelve songs is one rec with twelve tracks. If a disc has two symphonies by two
  orchestras, each is a part of it. If one orchestra plays both, neither needs a part.
- If performers alternate, tag the tracks. A part is for tracks that are next to each other.
- A rec at the top has a name. Below, only what has a name of its own does, such as an album in a box. A track is
  called after what it plays.
- A disc of highlights is tagged *Excerpt*.
- Commentary is a track that plays nothing, tagged *Commentary*. A lecture on an opera doesn't play the opera.
- `album_artist` is about the cover and isn't inherited, so say who plays as well.
- Every version of a song, such as a remix, plays the same work, and has a tag that says which variant it is.
- A work's `composer`, `composed` and period go on the whole work. If it took years, use the
  one it was finished in.
- An arrangement is a work of its own, with an `arranger`. The organ and orchestral
  *L'Ascension* are two works. So is a completion, which is by both composers and tagged *Completion*.
- `recorded` is the earliest date, and `released` the latest: that of the edition we have.
- A set that is known as one, like the *Well-Tempered Clavier* or *Winterreise*, is one work with parts. Songs that only
  share an opus are works of their own, and so are six quartets of one opus.
- The period is the work's, not the composer's: a composer can outlive one.
- Two people with one name need telling apart: *John Williams (guitarist)*.
- Two copies of the same track: import the better file, and let both tracks use it.
- Anything guessed gets tagged *Needs Review*, with the reason in the `note`.

# Importing

An agent reads what a set of files say about themselves, and writes a **batch**: the works,
recordings and new tags it found. A person reviews the whole batch before any of it goes
into the library. [`METADATA_GUIDE.md`](../METADATA_GUIDE.md) is all the agent is told.

It writes YAML by hand, in the shape of the library: works `W1`, `W2` with their parts,
and recordings `R1`, `R2` with their parts and tracks, which say what each song plays. It gets the
songs a page at a time. Every work has to say who wrote the music and the words and when
it was finished, where `unknown` is an answer and silence is not.
[`batch_yaml.py`](batch_yaml.py) turns that into the JSON that [`batch.schema.json`](batch.schema.json)
defines, and works out what follows from the rest, such as which tags are new.

[`import_batch.py`](import_batch.py) checks a batch and lists what is wrong with it, as errors
and warnings, and what is still `unknown`. It tries the whole import on a copy of the library, so the schema's own rules
count too. A batch with an error can't be imported. Warnings are for judgement: a new tag spelled
almost like another, a movement nothing plays, a recording made before the work was written, two
performances that would be taken for one. It
is a dry run unless told otherwise.

A big library is cut into batches of up to 128 songs, never through an album, and
[`describe.py`](describe.py) has many agents write them at once. [`batches.sql`](batches.sql) plans them.
A composer with more songs than that gets a chain of agents, one after the other: each adds pages to the same
document, sees every work that is there already, and leaves the next one a note. Albums that take judgement, such as arrangements and works
with several versions, go first or together, so that they can go to a better model.

Batches can't see each other's work, so [`merge_batches.py`](merge_batches.py) puts it together afterwards. Two works are one if
they have the same MusicBrainz entry, or the same name, composer and arranger; two names are one person
if MusicBrainz says so; two recordings are one album if they have the same MusicBrainz release. It joins only what is certain.
What it can't tell, it prints, for a person or another agent to settle in `same.yaml`. The 919
songs of the subset took 16 agents two minutes, and became 243 works and 163 recordings.

Facts about the files come from the files: [`import_media.py`](import_media.py) reads each one that is
new or has changed.

The app will work the same way, with batches kept in a staging area until they are approved.

## MusicBrainz

[MusicBrainz](https://musicbrainz.org) is an open encyclopedia of recorded music, and its core data
is public domain (CC0). We use it in two ways, and copy none of it into the library:

- **As a reference book.** The agent looks up who wrote a song or sang a role, and weighs that
  against what it knows. What it writes down goes in our own attributes, and nothing else does.
- **To say which thing we mean.** The `mbid` attribute holds MusicBrainz's permanent id. With
  it, anything else they know can be fetched later, without guessing again.

| ours | theirs |
|---|---|
| work | work |
| rec: a track | recording. Theirs is one track, so a performance of four movements has no id |
| rec: an album | release, which is one edition of an album |
| person or group tag | artist |

An id gets there in one of three ways:

- **From the file**, if an id in it can only mean one thing: an ISRC, or the table of contents
  of the CD it was ripped from. [The rules below](#without-agents) go by lengths and names too.
- **From the agent**, which gives the entry's number in MusicBrainz as `mb`. The import turns it
  into the permanent id, and warns if the entry has another name or another composer.
- **From another id.** If a work has one, so do the people credited on it: ours of the same name.

Two entries are sometimes merged. The old id still works on their site, and they publish a list
of these, so ours can be brought up to date.

## Without agents

[`mechanical.py`](mechanical.py) makes a library of every file, and asks nobody anything. It finds each one in MusicBrainz, and
takes the works, people and dates from there. The first rule that finds a file has it:

1. **The lengths of a CD's tracks.** MusicBrainz knows where each track of 1.4 million CDs starts, to 1/75 of a second. Different
   CDs hardly ever have the same lengths, so when every track of ours fits one, it's that CD. iTunes writes down how long a track was before
   it was compressed (`iTunSMPB`), so ours are as exact. Gracenote's id only says which files came from one CD: MusicBrainz
   doesn't have those.
2. **The same, for CDs that share a folder** with others.
3. **The times of all tracks**, to 2.5 seconds, if the names are alike too. That's for a CD whose exact lengths MusicBrainz doesn't have.
4. **The ISRC.**
5. **The title**, with a length within 3 seconds and a name in common.

If MusicBrainz has the recording but not what it plays, or nothing finds the file, the file's title is all there is. *Symphony No.1 in
A flat major, Op.55 - III. Adagio* is then looked for among Elgar's works, by its numbers, words and key. Otherwise it becomes a work of that name.
A file that no rule found is tagged *Needs Review*.

The rules can't weigh one source against another, as an agent does: a wrong date in MusicBrainz is a wrong date here. People and
groups have MusicBrainz's names (*Wiener Philharmoniker*), which the [guide](../METADATA_GUIDE.md) would have in English.

## Matching releases

A release is what gets tagged, so the first step is to find which release each CD is. [`match.py`](match.py) does it in DuckDB, by the lengths of the
CD's tracks. It leaves every step as a table in `tagging.db`. [`TAGGING_V2.md`](../TAGGING_V2.md) has the whole design and the results. Names don't make a match: they only choose between editions, and
back up CDs of one or two tracks.

1. **Group files into CDs**, by table of contents, Gracenote's id, or album and disc number. iTunes added each CD in order, so where
   track numbers start again, so does a CD.
2. **Compare** each CD with everything in MusicBrainz that has as many tracks. The error is the root mean square of the differences.
3. **Compare what is left, cut differently**: the same tracks, but in a longer CD, or with one that differs.
4. **Choose the edition**: a set that we have most of, then the names most like ours.

| Confidence | 5 tracks or more | 3 or 4 tracks | 1 or 2 tracks | Then |
|---|---|---|---|---|
| exact | the same number of samples | the same | | accept |
| high | 1 s | | | accept |
| medium | 3 s, or 90% of it fits a longer CD | 1 s | | a cheap agent checks |
| low | 8 s, or 60% of it fits | 3 s | 1 s, and the names are alike | a cheap agent checks |
| ai | | | | a better agent searches |

The limits come from `--check`, which matches CDs that don't exist, made of tracks from ours. None of 5,060 came out exact or high. Short CDs need
closer limits because any one or two lengths are on some release. One doubtful CD puts its whole release in the cheaper agent's queue.

It can't tell editions with the same lengths apart: more than half of the CDs that it accepts fit several releases equally well.

# Queries

A query is JSON, built by the UI. A playlist is a stored query, so it changes as
the library does. It finds works, albums and tracks alike, without being
told which to look for, then turns them into a list of tracks.

For this, the library is one graph. It isn't stored as one: the tables above
already hold it.

| | contains |
|---|---|
| **rec** | recs |
| **work** | works, and the tracks that play it |

## Format

```ts
type Query = {
  v: 1;
  where: Where;
  sort?: { attr: AttrId; desc?: boolean }[];  // omitted: use the default
};

type Where =
  | { _op: "AND"; terms: Where[] }
  | { _op: "OR"; terms: Where[] }
  | { _op: "NOT"; term: Where }
  | { _op: "IN"; term: Test };                 // a track, or something that contains it, passes

type Test =                                    // about one node: what is said of it, and what it inherits
  | { _op: "AND"; terms: Test[] }
  | { _op: "OR"; terms: Test[] }
  | { _op: "NOT"; term: Test }
  | { _op: "TAG"; tag: TagId; attr?: AttrId }  // this tag, or one that implies it; as this attr, or as any
  | { _op: "ATTR"; attr: AttrId; cmp: "=" | "<" | "<=" | ">" | ">="; value: string | number }
  | { _op: "HAS"; attr: AttrId }               // any value at all
  | { _op: "NODE"; id: NodeId };               // this very node

type TagId = `tag_${string}`;
type AttrId = `atr_${string}`;
type NodeId = `${"wrk" | "rec"}_${string}`;
```

Mahler, either in a minor key or a symphony, recorded after 1960, and not on any
live album:

```ts
const query: Query = {
  v: 1,
  where: { _op: "AND", terms: [
    { _op: "IN", term: { _op: "TAG", attr: "atr_composer", tag: "tag_mahler" } },
    { _op: "OR", terms: [
      { _op: "IN", term: { _op: "TAG", tag: "tag_minor" } },
      { _op: "IN", term: { _op: "TAG", tag: "tag_symphony" } },
    ] },
    { _op: "IN", term: { _op: "ATTR", attr: "atr_recorded", cmp: ">", value: "1960" } },
    { _op: "NOT", term: { _op: "IN", term: { _op: "AND", terms: [
      { _op: "TAG", tag: "tag_live" },
      { _op: "TAG", tag: "tag_album" },
    ] } } },
  ] },
};
```

**One `IN` is about one container.** Above, a single rec has to be both *Live* and
an *Album*. It sees what the container inherits from above it in its own tree, so the conductor can be said of the album
and the date of a part. Two `IN`s can be satisfied by two: the work is a symphony, and the
movement is in a minor key. "Solti" and "symphony" are always two, since one is said of a rec and the other of a work.

**Mind where `NOT` goes.** To leave out what's on a compilation, write `IN(Swift) AND NOT IN(compilation)`. `IN(Swift
AND NOT compilation)` only asks for something by Swift that isn't itself a compilation, and a track on one
is just that.

**Dates** cover the whole period named. `= "1970"` includes March 1970, and
`> "1960"` starts in 1961.

**Two things are errors.** A query must say what to find, not only what to leave out.
And it must not name something deleted: ignoring a lost `NOT live` would let
everything live in.

## From query to playlist

1. **Search** tests every track, with all that holds for it, and the works above it.
2. **Trim** keeps the biggest works that match along with everything inside them, and then the biggest recs of which
   every track matches. All of Mahler gives his works. Without the live recordings, a work that has one gives way
   to its other tracks. An album from 1966 with one track from 1965 gives way to the others too.
3. **Flatten** plays each album found, from top to bottom. Everything else found comes
   down to tracks, in the order below. A track is played once.

`sort` lists attributes, and things without a value go last. Albums and other tracks are
sorted together, in one list:

| | default sort | then always |
|---|---|---|
| **an album** | album_artist, released, or else as below | name, then position in it |
| **any other track** | composer, composed | work, the rec it is in, position in that |

For a track, the value is the closest one: from the track up to the album, and then from the work it
plays up. So a performance stays together and its movements in order, unless its tracks have values of their own.

**Handmade playlists** are a tag, or a number attribute that holds the order: give
each thing its number under `road trip`, then find `IN` `HAS` *road trip* and sort by it.

## Running it

[`query.py`](query.py) writes SQL for each query and keeps nothing in memory between them: the
database is the only copy. The search

1. turns each tag into the ids that imply it: *Minor* becomes *C Minor* and so on;
2. starts from the condition with the fewest taggings, and walks down from there;
3. walks up from those nodes, to see which other conditions hold around them.

Each walk is one recursive query with a part for each table. Don't put the graph in
a view: SQLite then copies every link in the library before each walk. The `CROSS
JOIN`s and `+`s hold SQLite to the plan.

## Open questions

- **Several recordings of one work.** A query for Kreisleriana plays all three, back
  to back. Should it pick one?
- **Songs** sort by songwriter by default, which scatters an artist's. Should the
  default depend on what is found?
- **Spelling.** `dvorak` doesn't find `Dvořák`. Fold accents in the app, or store
  aliases?
- **What is said of a tag** can't be searched through: "Austrian composers", when
  *austrian* is on *Gustav Mahler*. That needs a query within a query.
- **Slugs.** Should each tag also have a unique name like `late_romantic`, for writing
  queries by hand?
- **Catalog numbers** are text, so `K. 9` sorts after `K. 387`. Do they need a type of
  their own?
- **Names by formula.** Should a work's name be made from its metadata, to keep names
  consistent?
- **Arrangements** don't point to the original.
