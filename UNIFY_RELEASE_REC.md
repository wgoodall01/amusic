# One tree of recordings: unifying `release` and `rec`

Status: built on 2026-12-26. This is why it is as it is. [`prototype/README.md`](prototype/README.md) has the design
as it is now.

A library had works, recordings, releases and tracks. Now it is two trees and the files:

- **`work`**: what was written. A tree, as it is now.
- **`rec`**: what was recorded. A tree too. Its leaves are **tracks**, and its top level is an album, a
  set, or whatever else belongs together.
- **`asset`**: a media file. This was the `track` table.

Each track says which leaves of the `work` tree it plays. `release` and `release_rec` are gone.

What was built without having been discussed is marked *(proposed)*.

# Why

A `rec` was one performance of one work, made of tracks, and a `release` was a list of `rec`s. That fits a
symphony. It doesn't fit an album of songs, or a disc with two orchestras on it.

In the library of 919 tracks that we design against:

- **Most recs are only a track.** 225 of 278 have one track. *Revolver* is 14 recs of one track each, all
  called "The Beatles, 1966". Its page lists 14 recordings, not an album.
- **The same things are said again and again.** All 14 say *The Beatles*, *rock* and 1966.
- **Album order gets lost.** A release lists whole recs, so recs can't interleave. *The Firm* alternates Dave
  Grusin's score with songs by others. We play his eight tracks, and then the five songs.
- **Sharing goes unused.** A rec can be on several releases, which is the main reason to keep the two apart.
  None is on more than one. A song can be, in two recordings: *Eleanor Rigby* is on *Revolver* and on *1962–1966*.
- **Half of the recs have no release.** 139 of 278, because a release had to be something really sold. So the
  same kind of thing is stored in two ways.
- **An agent has to describe three things.** In what the agents wrote for this library, recordings and albums
  were 42% of the text and works 53%. It isn't clear to an agent what belongs on a rec and what on a
  release.

We also need something that neither table offers: to say something about **part of a release**, such as who
plays the second of two symphonies.

## What MusicBrainz does

| MusicBrainz | here |
|---|---|
| [release](https://musicbrainz.org/doc/Release): one edition of an album | a top-level rec, usually |
| [medium](https://musicbrainz.org/doc/Medium): a disc | nothing: see [Discs](#discs) |
| [track](https://musicbrainz.org/doc/Track): a place on a medium, which points to a recording | a track, which is a leaf of `rec` |
| [recording](https://musicbrainz.org/doc/Recording): the audio of one track, which releases can share | nearest to an asset, though theirs isn't a file |
| [work](https://musicbrainz.org/doc/Work) | work |

Their recording is a single track. A symphony in four movements is four of them, and nothing says that they
belong together. There's nothing between a medium and its tracks either, so performers are
[credited on every recording](https://musicbrainz.org/doc/Style/Relationships). People who edit classical music
there have [asked for groups of tracks](https://community.metabrainz.org/t/mb-enhancements-for-classical-music/460114)
for years.

So we take their distinction between a track and its audio, and add the grouping that they lack.

# The model

```sql
-- Something recorded: an album, a set, a part of one, or a single track. A tree, like work.
CREATE TABLE rec (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'rec_*'),
  parent_id TEXT REFERENCES rec(id) ON DELETE CASCADE,
  position  INTEGER,                    -- order among siblings; NULL at the top
  name      TEXT,                       -- "Revolver". Optional below the top
  notes     TEXT,
  asset_id  TEXT REFERENCES asset(id),  -- its file. A rec with one is a track, and has no children
  UNIQUE (parent_id, position),
  CHECK ((parent_id IS NULL) = (position IS NULL)),
  CHECK (parent_id IS NOT NULL OR name IS NOT NULL)
) STRICT;
CREATE INDEX rec_asset ON rec(asset_id);

-- What a track plays, in order. From a leaf to a leaf.
CREATE TABLE rec_work (
  rec_id   TEXT NOT NULL REFERENCES rec(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  work_id  TEXT NOT NULL REFERENCES work(id),
  PRIMARY KEY (rec_id, position),
  UNIQUE (rec_id, work_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX rec_work_work ON rec_work(work_id);

-- One media file. The same columns as track has now, without its place in a rec.
CREATE TABLE asset (
  id              TEXT PRIMARY KEY CHECK (id GLOB 'ast_*'),
  path            TEXT NOT NULL UNIQUE  -- under the media root, in NFC
                  CHECK (path <> '' AND path NOT GLOB '/*'),
  mtime           INTEGER NOT NULL,
  blake3          BLOB CHECK (length(blake3) = 32),
  audio_blake3    BLOB CHECK (length(audio_blake3) = 32),
  chromaprint     TEXT,
  cddb_id         TEXT,
  itunes_store_id INTEGER,
  isrc            TEXT,
  title           TEXT NOT NULL,        -- as the file has it; evidence, not truth
  duration_ms     INTEGER
) STRICT;
CREATE INDEX asset_blake3 ON asset(blake3);
CREATE INDEX asset_audio_blake3 ON asset(audio_blake3);
```

`work` doesn't change. `track_probe` becomes `asset_probe`, by `asset_id`.

**"Track" is now only a word**, for a rec that has an asset. No table has that name.

## Examples

An album of songs. Everything the songs share is said once:

```
Revolver                         The Beatles, rock, recorded 1966, released 1966
├─ track 1                       plays Taxman
├─ track 2                       plays Eleanor Rigby
└─ ...
```

A set with two orchestras or ensembles. Each part has its own people:

```
Turangalîla-symphonie / Quatuor pour la fin du temps       released 1987
├─ part 1                        Rattle, City of Birmingham Symphony Orchestra, recorded 1986
│  ├─ track 1                    plays Turangalîla-symphonie › Introduction
│  └─ ... 10 tracks
└─ part 2                        Gawriloff, Deinzer, Palm, Kontarsky
   ├─ track 1                    plays Quatuor pour la fin du temps › Liturgie de cristal
   └─ ... 8 tracks
```

Performers who alternate. The tracks stay in order, and each says who plays:

```
The Firm                         released 1993
├─ track 1                       Dave Grusin, 1993      plays The Firm › Main Title
├─ track 2                       Jimmy Buffett, 1993    plays Stars on the Water
├─ track 3                       Dave Grusin, 1993      plays The Firm › Mitch & Abby
├─ track 4                       Lyle Lovett, 1987      plays M-O-N-E-Y
└─ ...
```

# Rules

## 1. A track is a rec with an asset

It isn't just a rec without children, or an empty album would look like a track. A track never has children.

**A track can be missing its file.** A rec below the top, with no asset and nothing in it, is a track that we know of
but don't have. It keeps its place and number on the album, and may say what it plays, but can't be played. The API calls
it a `missing_track`.

- Only add one when there's evidence: a matched MusicBrainz release, or a gap in the track numbers. Never guess its name.
- Taking the last track out of a part deletes the part too, or it would look like a missing track.
- At the top, a rec with nothing in it is an empty album.

A track can also be at the top, with no parent, if it's a song that belongs to nothing.

## 2. One file per rec

`rec.asset_id` points from the track to its file. So:

- A track has exactly one file.
- **Several tracks can share a file**: editions of *1989* that have the same songs need only one copy of each.
- An asset that no rec points to is a file that nobody has catalogued yet. Deleting a rec leaves its assets.
- An asset can't be deleted while a rec points to it.

One track in several formats, such as FLAC and AAC, isn't possible for now. That would need a table between the
two. Until then, keep the better file.

## 3. Leaves play leaves

`rec_work` only links a track to a work that has no parts. It's many to many: one file can run through several
movements, and one movement can take several tracks. A track that plays nothing, such as applause or commentary, has no rows.

Nothing is stored higher up, because it can be worked out: **a rec plays whatever its tracks play**.

- A whole symphony in one file links to each of its movements. This is already the rule.
- **Commentary plays nothing**, so it has no rows. To hear it, find that recording and play it.
- 918 of the 924 links we have go to a leaf. The other six are commentary, and go away.
- **A work can stop being a leaf.** If *Act I* gets scenes, its links must move in the same operation. They go
  to all the scenes, in order, until somebody narrows them down. *(proposed)*

## 4. The tree of recs follows who played, not what they played

`work` already knows how the music is divided. Solti's *Siegfried* is one rec with 51 tracks, and has no recs for
the acts.

**Add a level only if there's something to say about it:** other performers, another date, a second take, or an
album within a box. Most albums need none.

If performers alternate, tag the tracks. A part is for tracks that are next to each other.

## 5. Tags go down the tree

Say a thing on the highest rec where it's true of all that's below, and don't repeat it further down. Whether it
also holds for what's inside is a flag, `inheritable`, on every tag and every attribute:

- **A tag in an attribute, or a value:** only the attribute's flag counts. If it isn't inheritable, what's inside gets
  nothing, not even the tag by itself. Dave Grusin is the cover artist of *The Firm*, but doesn't play on Jimmy
  Buffett's track.
- **A tag without an attribute:** the tag's flag counts.

| | inheritable: about the music inside | not: about this thing itself |
|---|---|---|
| attributes | composer, librettist, arranger, conductor, soloist, vocalist, performer, recorded, composed, released | album artist, nickname, opus and catalog numbers, MusicBrainz ids |
| tags | people, groups, genres, periods, instruments, variants, christmas | types, keys, album, single, EP, compilation, needs review |

A new tag gets its flag from its kind: off for a type or a key, and on for the rest.

**What's inherited is never stored**, only worked out when it's needed. So each part of the app can choose. Search,
the player and the names of performances use all of it. The page of a tag lists only what has that tag directly. An
editor shows what's inherited too, but greyed out, with where it comes from.

Of what is inherited:

- **An attribute with a single value**, such as `recorded`: the closest one counts. An album from 1966 can have a
  track from 1965.
- **All others add up.** A soloist on one track joins the orchestra on the album. There's no way to take a tag
  back lower down, so don't put it on the album unless it's true of every track.

A work's tags go down to its parts in the same way: the composer is on the work.

What is only about the album as a thing, such as its `_album_artist` and `eid_mb_release`, goes on the album, and
isn't inherited. An album in a box doesn't get the box's.

### The album artist

There's no attribute called *Artist*. `_album_artist` says whose record it is: whoever the cover credits, even if that's
the composer. Who plays is another question, so say both, although the answers are often the same.

- **Every album, single, EP and compilation gets one**, unless it's by various artists. Leaving it out is how we say
  that. There's no tag called *Various Artists*, and a label isn't an artist because it put the album together.
- **A performance that isn't an album doesn't need one.**
- **The albums by someone are those with them as `_album_artist`.** Compilations that they only have a track on aren't
  among them, but they do appear on those. Tracks don't inherit it.
- Where the artist and the performers are the same, a page says the name once. *(not built yet)*
- Who performs only some of an album's tracks needs a place on its page: "performed by X, and includes tracks performed by Y
  and Z". As names add up, such people are only on the tracks. *(not built yet)*

| | album artist | who plays |
|---|---|---|
| *Revolver* | The Beatles | The Beatles |
| *Salome* | Richard Strauss, Vienna Philharmonic, Dohnányi, Malfitano | conductor: Dohnányi; vocalists: the whole cast; performer: Vienna Philharmonic |
| *The Best of Sam Cooke*, a compilation | Sam Cooke | Sam Cooke |
| A label's compilation | | someone else on each track |

### Who plays

Four attributes say it, all of them inherited. Each takes a person or a group:

- `_conductor`.
- `_vocalist`: sings, out in front. The cast of an opera, and the singer of a song.
- `_soloist`: plays out in front, without singing. It can be a group, such as a quartet that plays with an orchestra.
- `_performer`: whoever else it's by. An orchestra, a choir, a band, a producer.

### Pop

In pop, people listen to a record, and the song comes second.

- **Each release is a rec at the top**: the single, the album, the deluxe edition. Each song is a work at the top.
- **All versions of a song play the same work**, on whichever records they are. So the page of the song shows every mix of
  it. An arrangement of a classical piece is still a work of its own.
- **A tag of the kind `variant`** says how a version differs from the usual: *live*, *remix*, *instrumental*, *radio edit*,
  *extended*, *acoustic*, *cover*, *alternate take*, and *standard* for a jazz standard. The app shows whatever variants there are, and knows none by name.
- **A single with one song is a track at the top**, with an album artist. It isn't an album with a track in it. That's
  inconsistent, and we can live with it.
- **Two tracks can share an asset** only if their files are identical.

## 6. A performance is worked out, not stored

The page of a work compares performances of it. No row stands for one any more, so this is the definition:

> **A performance of a work is all the tracks with the same parent that play some of it.**

A track at the top is a performance by itself.

| | performances |
|---|---|
| *Revolver* | 14, of one track each |
| The set with *Turangalîla* | two: its ten tracks, and the eight of the *Quatuor* |
| *The Firm* | Grusin's score is one of eight tracks, though they aren't next to each other. Each song is another |

- **It has no id.** It's known by the work and the parent, `(work_id, rec_id)`. That's what the player already
  takes for a work.
- **Two takes of one song on an album need a part each**, or they'd count as one performance. The same goes for
  a song and its remix, and for two performances of a symphony in one box. `import_batch.py` insists on it if their
  variants differ, and warns if a work comes up twice under one parent with other tracks in between.
- **Its label comes from tags**: "Georg Solti / Chicago Symphony Orchestra, 1970". It uses what holds for all of its
  tracks, and falls back on the name of the rec. The importer makes up such names already, and stores them in
  `rec.name`. Now they're made when they're shown, so they can't go out of date. *(proposed)*

## 7. It doesn't matter whether it was sold

A top-level rec is whatever belongs together: an album, a box set, a radio broadcast, or 80 songs
by Louis Armstrong. If it is an album, tag it *album*, and say who its [album artist](#the-album-artist) is. `released`
and `eid_mb_release` are there for when they're known.

This replaces the old rule that a release has to be something really released.

## Names

A rec at the top has a name. Below that, a name is optional, and is only for what has one of its own, such as an
album in a box. Without one: *(proposed)*

- a track is called after what it plays, or else its asset's `title`;
- a part is called after the works in it, with the label of the performance.

## Discs

A disc isn't a level of the tree. *Turangalîla* starts on one disc and ends on the next, and a performance has to
stay under one parent. `position` runs through all the discs. If we want to show the number of the disc, it can be
an attribute of the track. *(proposed)*

# Attributes

What can be tagged is now a work, a rec or a tag. An asset can't be: it only has facts about the file.

| attribute | was on | now on |
|---|---|---|
| `_conductor`, `_soloist`, `_recorded` | rec | rec |
| `_artist`, now `_album_artist`, `_released`, `eid_mb_release` | release | rec |
| `eid_mb_recording` | track | rec, but only makes sense on a track |

In `attr.applies_to`, `track` and `release` become `rec`. `NodeKind` loses both. `attr` and `tag` both get
`inheritable INTEGER NOT NULL CHECK (inheritable IN (0, 1))`. See [rule 5](#5-tags-go-down-the-tree).

# Search

The graph has one link fewer. A rec contains recs, a work contains works, and a work contains the tracks that play it.

**Rule 5 changes what a query means.** Now, one `IN` is about one node and what is said of it directly. If the
conductor is on the album and the date is on a part, "conducted by Solti *and* recorded in 1970" finds nothing.
So a test on a node has to see what the node inherits from above it in its own tree. *(proposed)*

- `NOT` sees it too.
- What isn't inheritable still finds what's inside: "symphony" finds the work, and so all that plays it. It only
  can't be combined, in one `IN`, with what's said of a part.
- **The closest date counts here as well.** An album from 1966 mustn't bring along its one track from 1965, so a
  match on a rec no longer covers everything inside it. Test the tracks with all that they inherit, and then show the
  biggest recs of which every track matches.
- One `IN` still doesn't mix a work's tags with a rec's. "Solti" and "symphony" are two `IN`s, as now.

It works in `prototype/query.py`. With 100,000 tracks, `bench.py` finds what most queries ask for in under 0.1 s. The
broadest are slower than before: everything classical takes 3 s, where it took 0.9 s.

**Order:** a rec plays from top to bottom, depth first, by `position`. The rest of the sorting stays as it is, with
performances in place of recs.

# Keeping it true

A row's own constraints are in the schema. These need more than one row, so they belong in `validate` in the
repos, since there are no triggers. The app can't change recs or the parts of works yet. So of these, only the last
is there, and the others are due with the first endpoint that does:

| | |
|---|---|
| `rec` | A track has no children. A rec isn't inside itself. |
| `rec_work` | The rec is a track, and the work has no parts. |
| `work` | Giving parts to a work that tracks play moves their links down, in the same transaction. |
| `tagging` | Deleting a rec deletes what's said about it and about everything in it. |

# What changes

**API.** `/release` goes away, and `/rec` covers everything.

- `recs/search` lists the top level. If it finds something lower down, it says where that is with a `path`, as
  works do.
- `getRec` returns the whole tree with its tracks, as `getWork` does for a work.
- `getWork` returns performances: the rec they're in, their label, and their tracks.
- The player's `Track`, `Rec` and `Release` become one `Rec`. `Work` keeps its `work_id` and `rec_id`.
- **The address of a music file keeps the id of the track, not of the asset.** Two tracks can share an asset, and
  the queue has to know which of them is playing. The server looks up the file. *(proposed)*

**Web app.** One page for a rec, which shows its tracks in order, under headings for the parts. *Revolver* becomes a
list of 14 songs. The list and page of releases go away. The page of a work offers performances to choose from.

**Agents.** They describe two trees of the same shape, works and recordings. `albums` goes away. A draft:

```yaml
recordings:
  R1: {name: Revolver, album_artist: The Beatles, performers: The Beatles, genre: rock, recorded: 1966, released: 1966, mb: 92,
       tracks: {S4: W4, S5: W5, S6: W6}}
  R2:
    name: Turangalîla-symphonie / Quatuor pour la fin du temps
    released: 1987
    tracks:
      R2.1: {recorded: 1986, conductor: Simon Rattle, groups: City of Birmingham Symphony Orchestra,
             tracks: {S20: W30.1, S21: W30.2}}
      R2.2: {recorded: unknown, soloists: [Saschkó Gawriloff, Hans Deinzer, Siegfried Palm, Aloys Kontarsky],
             tracks: {S30: W31.1, S31: W31.2}}
  R3:
    name: The Firm
    released: 1993
    tracks:
      S18: {plays: W18.1, recorded: 1993, soloists: Dave Grusin}
      S27: {plays: W20, recorded: 1993, vocalists: Jimmy Buffett}
```

By estimate, that's about a quarter of the text that *Revolver* takes now. We haven't measured what it does to the
cost of a whole library. Works, the larger half, stay the same.

**Everywhere else:** the importer and its checks, `merge_batches.py`, `mbids.py`, `query.py`, `METADATA_GUIDE.md`, the
design in `prototype/README.md`, and the tests of all these.

# Converting a library

Nothing was deployed, so a script did this once, on a copy of each file, and isn't kept:

1. Each track becomes an asset, and a rec that points to it. Both keep the random part of its id: `trk_X` becomes
   `ast_X` and `rec_X`.
2. Each release becomes a rec at the top.
3. For each rec on a release: if it has several tracks next to each other, and something to say that isn't true of the
   whole release, it becomes a part. Otherwise its tracks go directly on the release, and what was said of it goes on them.
4. Put the tracks in the order of the disc and track numbers in their files, not that of `release_rec`. This repairs
   *The Firm* and *Turangalîla*.
5. Recs without a release go to the top, single songs too. Nothing is worked out from folders: somebody can put
   songs together later.
6. Move up whatever is true of everything below.
7. `track_work` becomes `rec_work`. Links from commentary are dropped, which
   includes all six that don't go to a leaf. Works that only commentary plays are deleted.
8. Drop the made-up names, such as "The Beatles, 1966", from recs below the top.

Then check: as many assets as there were tracks, every track but commentary plays what it did, and every track has the performers
and the date that it had before.

# What we decided against

- **A tree of releases over a separate table of tracks.** Nearly this design. But parts and tracks would need one
  order across two tables, and a file could be on only one release.
- **MusicBrainz's layout**, with performers on every track. It has nowhere to say something about part of a release,
  and the 909 taggings on recs would become about 6,700.
- **Keeping `rec` as a section of one release.** The smallest change, but there are still three things to describe,
  performers can't alternate, and boxes can't nest.
- **Linking recs to works at any level.** It says the same thing in several ways, and every query has to handle all
  of them. What a rec plays can be worked out from its tracks.
- **`asset.rec_id`, from the file to the track.** It would allow several formats of a track, but not a file on
  several albums.

# Still open

- **The same audio twice.** Playing everything by the Beatles plays *Eleanor Rigby* twice, once for each album. Shuffling
  or a broad search could skip repeats of the same file, or of the same `audio_blake3`. Playing an album shouldn't.
