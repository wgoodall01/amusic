# Describing music for amusic

amusic is a music library for people who care what they are listening to. An ordinary player has
a list of files with an artist and a title. amusic knows the **music**: that a file is the third
scene of an act of an opera, who wrote it, who wrote the words and when, and that another file,
thirty years younger, is the same scene sung by other people. Its owner browses by composer, by
work, by decade, and compares performances.

You are given songs from somebody's old iTunes library. The labels on them are what a CD ripper or
a hurried person typed: short, inconsistent, sometimes wrong, and silent about most of what matters.
They are there to tell you **which music this is**. What you then write down is what is true of
that music, as a well-read record collector would, from what you know and what you can look up.

## How to work

The songs are on pages, `songs/01.txt`, `songs/02.txt` and so on. Take one page at a time. For each
piece on it, stop and think: what is this, who wrote it, who wrote its words, when? Then write the
page's descriptions to `batch/01.yaml`, `batch/02.yaml` and so on. **Write
every page by hand**, the way you would write liner notes. Don't generate it with a script, or
translate the song list with patterns and lookup tables: each answer is a judgement about one piece
of music, and a script can only repeat what the labels say. To save typing, use [anchors](#saying-something-once).

Numbers go on from one page to the next. If page 2 has another recording of a work from
page 1, its tracks play `W7` again, with no need to describe `W7` twice. If an album goes on over
two pages, the second page has only the rest of its tracks: `R3: {tracks: {S31: W9.4}}`.

`./check` reads all the pages so far. It lists **errors**, which are mistakes in the form;
**warnings**, to look at; and what is still **open**, by name. `./check --show` prints each song
next to what you say it plays. The work is good when a collector reading it would learn something
true about every piece, and find nothing to correct.

## The two things to describe

**A work** (`W1`, `W2`, ...) is what was written: *Tosca*, or *How High the Moon*. It exists
if nobody ever plays it. It has a composer, a year, words by somebody. If it has acts, scenes or
movements, they are its parts, numbered like a table of contents: `W1.2` is the second part of `W1`,
and `W1.2.1` is the first part of that.

**A recording** (`R1`, `R2`, ...) is what was recorded: an album, a set, or a single song. It has
tracks, each of which is one of the songs, and says which work it plays. What is true of the whole album, such as who
plays, is said once, on the album. What is true of one track is said there. If an album has several works, or a work
is on several albums, each work is still described once.

## An example

These songs:

```
ALBUM Tosca (Highlights)
  album credit, artist: Callas, Di Stefano, Gobbi; De Sabata
  album credit, composer: Puccini
  file tag year: 1997
  S1  Tosca - Mario! Mario! Mario!  (4:21)
  S2  Tosca - Recondita armonia  (2:51)
  S3  Tosca - Vissi d'arte  (3:14)

ALBUM Jazz Favorites
  S4  How High The Moon (Live)  (6:58)  [artist: Ella Fitzgerald; year: 1960]
  S5  How High The Moon  (2:07)  [artist: Les Paul & Mary Ford; year: 2003]
```

are described like this:

```yaml
about: Tosca highlights with Callas, and two recordings of How High the Moon.

groups: [La Scala Orchestra]

works:
  W1:
    name: Tosca
    composer: Giacomo Puccini
    librettist: [Luigi Illica, Giuseppe Giacosa]
    composed: 1899
    mb: 12575323
    type: opera
    period: late romantic
    parts:
      W1.1: Act I
      W1.2: Act II
      W1.3: Act III
  W2:
    name: How High the Moon
    composer: Morgan Lewis
    librettist: Nancy Hamilton
    composed: 1940
    mb: 7409205
    type: song

recordings:
  R1:
    name: Tosca
    album_artist: [Maria Callas, Giuseppe Di Stefano, Tito Gobbi]
    released: 1953
    mb: 269455
    recorded: 1953
    conductor: Victor de Sabata
    vocalists: [Maria Callas, Giuseppe Di Stefano, Tito Gobbi]
    performers: La Scala Orchestra
    tags: excerpt
    notes:
      recorded: Originally 1997, corrected to 1953 on import
    tracks:
      S1: W1.1
      S2: W1.1
      S3: W1.2
  R2:
    recorded: 1960
    vocalists: Ella Fitzgerald
    genre: jazz
    variant: live
    tracks:
      S4: W2
  R3:
    recorded: 1951
    soloists: Les Paul
    vocalists: Mary Ford
    genre: pop
    notes:
      recorded: Originally 2003, corrected to 1951 on import
    tracks:
      S5: W2
```

Look at what the answer knows that the songs don't say: who wrote the words of *Tosca*, that *Vissi
d'arte* is in Act II, who wrote *How High the Moon* at all, and that 1997 and
2003 are when discs came out. *Jazz Favorites* is a name that somebody made up to file things under, so its two
songs are recordings by themselves, without a name.

## What each field asks

**Of a work**

| | |
|---|---|
| `name` | What would a listener call it? *Symphony No. 5*, *Die Walküre*. The composer, opus and key have fields of their own. |
| `composer` | Who wrote the music? Full names. Everyone who is credited with it, as a list: a song published as by two partners has both, whichever of them had the idea. `traditional` for a folk song or a spiritual that nobody is known to have written. |
| `librettist` | Who wrote the words, be it a lyric, a libretto or a poem? For a pop song by one person, that is the same person again. `none` for music without words. |
| `composed` | In what year was it finished? This is often a year or more before it was first performed, staged or recorded. A piece that was revised later is still from the year of its first version: *Rhapsody in Blue* is from 1924, whichever orchestration is played. A revision can go under `notes`. |
| `arranger` | Who arranged it, if this is an arrangement? An arrangement is a work of its own, even by the same composer: *L'Ascension (organ)*. Its `composer` is still whoever wrote the music in the first place, and `composed` is when the arrangement was made. A jazz or pop performance of a song is not one. |
| `type` | What sort of piece is it? One of the types below. |
| `period` | For classical music: which period is this piece? |
| `genre` | *classical*, for a classical piece whose type doesn't already say so, such as a concerto. |
| `key`, `opus_no`, `catalog_no`, `nickname`, `instruments` | Whatever it has: `A minor`, `76/3`, `K. 387`, `Emperor`, `[violin, orchestra]`. |
| `mb` | Which entry is it in MusicBrainz? The number after `mb` in a lookup: `mb: 12575323`. It is the entry for this very piece: the whole opera, and for an arrangement the arrangement's own. `none` if there isn't one. The entry may be for a later version, with that version's year on it: `composed` is still about the first. |
| `parts` | What is it divided into? See below. |

**Of a recording**

| | |
|---|---|
| `tracks` | Which work, or which part of it, does each song play? A list, if it plays several. Name the smallest parts: a file with a whole symphony plays all of its movements. `none` for applause, talk and commentary. |
| `recorded` | When did these people play this? The file's year may be that, or when a disc came out, or even when the piece was composed. |
| `conductor` | Who conducted? |
| `vocalists` | Who sings, out in front? The singer of a song, the cast of an opera: their names are enough. The credit on a box set covers everything in the box, so not all of them need be in this one. |
| `soloists` | Who plays out in front, without singing? The pianist, a concerto's violinist, a saxophonist who leads the band. It can be a group, such as a quartet that plays with an orchestra. |
| `performers` | Who else is it by? The orchestra, choir, quartet or band, or a producer. In jazz, also every player who is named, beside the band if it has a name: see [Jazz](#jazz). Each person or group has only the closest of these four, or both of two that are true: Louis Armstrong sings and plays. |
| `variant` | How does this differ from the usual recording of the work? *live*, *remix*, *instrumental*, *radio edit*, *extended*, *acoustic*, *cover*, *alternate take*. A list, if several are true. Leave it out if none is, as in most classical music. It is *live* if there was an audience when it was recorded, in any kind of music: an opera taped at a festival is, and a studio recording isn't. |
| `genre` | *jazz*, *pop* or *rock*. |

These can also be said of one track, or of a [part of the album](#albums). These are only for the album, or for a single:

| | |
|---|---|
| `name` | What is it called on the cover? |
| `album_artist` | Whose record is it? Whomever the cover credits, even if that is the composer. Always say, but leave it out if it is by various artists. This is not about who plays, so say that too, even if it is the same. |
| `released` | When did it come out? |
| `mb` | Which release is it in MusicBrainz? The number in a lookup, or `none`. |

`composer`, `librettist`, `composed` and `mb` are asked of every work, `recorded` of every track that plays one,
and the cast of every recording of an opera. You know a great deal of music, so most of these you can answer straight away. When you
have thought about it, looked it up, and still can't tell, the answer is `unknown`.

**Never guess what goes in a note.** A note is the fine print: a singer's role, a soloist's instrument
(`soloists: {Yo-Yo Ma: cello}`), why a date was changed. It is only for what the file or a lookup tells you in
so many words. The name of the singer is worth having by itself, and most names have no note.

Anything can have a note, under `notes`, by the field it is about: `notes: {composed: Revised in 1919}`.
If you give a date that contradicts the file, say so in these words: `Originally 1997, corrected
to 1953 on import`. Quote a note with a comma in it, or YAML takes it for two:
`notes: {recorded: "Originally 1997, corrected to 1953 on import"}`. A note is read on its own, long after the batch is
gone, so write *the second disc* and not *S16 to S26*.

## Saying something once

What is the same in many places can be written once, under `shared`, and named with `&`. `*name` puts it
in as a value, and `<<: *name` puts in all its fields. A field written out beside `<<` wins. A name works
within its own page.

```yaml
shared:
  rh: &rh [Richard Rodgers]
  ella: &ella {recorded: 1956, vocalists: Ella Fitzgerald, performers: Buddy Bregman Orchestra, genre: jazz}

groups: [Buddy Bregman Orchestra]

works:
  W8: {name: Manhattan, composer: *rh, librettist: Lorenz Hart, composed: 1925, type: song}
  W9: {name: Blue Moon, composer: *rh, librettist: Lorenz Hart, composed: 1934, type: song}

recordings:
  R9: {<<: *ella, tracks: {S11: W8}}
  R10: {<<: *ella, tracks: {S12: W9}}
```

Put in it what is truly the same, such as who plays on songs that are on no album together. What differs from piece to piece,
such as who wrote it and when, is a question to ask each time.

## Parts

- Name a part as the score does, in the original language, without its number: `Trauermarsch`.
  Give all the parts of a work, if you are sure of them, even if no song plays some.
- **An opera** has acts, and an act has scenes. Many songs can play one scene: a song is often
  named after the line that is sung first. A prelude or overture is a part of its own, before the
  scene it leads into, called what the score calls it, such as `Vorspiel`. A sung prologue is like an act.
- An opera without numbered scenes is divided where the setting changes, with a note that says so.
- A movement that a disc cuts into several tracks is still one part, and they all play it.
- A numbered set stays flat: *Catalogue d'oiseaux* is thirteen pieces, and not seven books of pieces.

## Albums

An album is a disc, set or record as it was sold. The songs' own album may be that, or a name somebody
made up to file things under: *Messiaen, Organ works*. Which release did these songs come out on?
Its title, performers and tracks tell you. If we have most of it, it is one recording, with its tracks in order.
If these songs were never sold together, each work is a recording of its own, without a `name`.

**Say each thing as high up as it is true of all that is below, and only there.** Most albums are by the same people
throughout, and need nothing on their tracks. If one track differs, say so on that track:

```yaml
recordings:
  R11:
    name: The Firm
    released: 1993
    mb: none
    recorded: 1993
    tracks:
      S13: {plays: W10.1, soloists: Dave Grusin}
      S14: {plays: W11, vocalists: Jimmy Buffett}
      S15: {plays: W10.2, soloists: Dave Grusin}
      S16: {plays: W12, vocalists: Lyle Lovett, recorded: 1987}
```

If a run of tracks has its own performers, as when a disc has two symphonies by two orchestras, make it a **part** of the album,
numbered like the parts of a work. A part has the same fields as a recording:

```yaml
groups: [City of Birmingham Symphony Orchestra]

recordings:
  R12:
    name: Turangalîla-symphonie / Quatuor pour la fin du temps
    released: 1987
    mb: none
    tracks:
      R12.1:
        recorded: 1986
        conductor: Simon Rattle
        performers: City of Birmingham Symphony Orchestra
        tracks: {S17: W13.1, S18: W13.2}
      R12.2:
        recorded: unknown
        soloists: [Saschkó Gawriloff, Hans Deinzer, Siegfried Palm, Aloys Kontarsky]
        tracks: {S19: W14.1, S20: W14.2}
```

Two performances of one work on one album are two parts, even by the same people: tracks that play the same work, right under
the same recording, are taken for one performance. Discs, acts and works need no parts of their own if the same people play.

**A track that we don't have** can still have its place on the album. It is numbered `M1`, `M2` and so on, through all the pages,
and stands where it belongs among the others:

```yaml
recordings:
  R13:
    name: Night Train
    album_artist: Oscar Peterson
    released: 1963
    mb: 1234567
    recorded: 1962
    soloists: {Oscar Peterson: piano}
    performers: {Ray Brown: double bass, Ed Thigpen: drums}
    genre: jazz
    tracks:
      S23: W16
      M1: {name: Georgia on My Mind, plays: W17}
      S24: W18
```

Add one only if something shows that it exists: the release that you give as `mb` has it (`./lookup tracks` lists them all), or the page
says that a track number isn't in the library. Give its `name` only from that release, and never guess it. What it `plays` may be a work that is on
these pages, such as the third movement of a symphony of which we have the other three. Don't describe a new work just for a missing track. If
nothing is known but that it exists, write `M1: unknown`. This is for an album of which we have most. Don't list what is
missing if we have only a few of its songs, or if the release may be another edition than ours.

An album is often sold again and again: for `mb`, take the edition with the same tracks as ours, and the earliest of
those if several do.

## Jazz

Who plays matters as much in jazz as what is played. The leader is the `soloists`, or the `vocalists` if they sing. **Everyone else who is named
is one of the `performers`**, each by name, and so is the band. Take the names from the file, a lookup, or what you know for certain of that
session, and don't fill up a line-up by guessing. If the file or a lookup says what somebody plays, put it in their note, as in
*Night Train* [above](#albums): `performers: {Ray Brown: double bass, Ed Thigpen: drums}`.

If the players change from track to track, say so on the tracks, or make each session a part of the album.

## Pop, and whatever is like it

In pop, rock and electronic music, people listen to a record, and seldom ask who else has recorded the song. The same two
trees hold it:

- **Each release is a recording**: the single, the album, the deluxe edition of the album. Say which it is under `tags`:
  *album*, *single*, *EP* or *compilation*.
- **Each song is a work**, of the type *song*, with words or without. It is there once, however many releases it is on. Their tracks all
  play it.
- **Every version of a song plays that one work**: the remix, the instrumental, the live recording and somebody else's cover.
  What sets it apart is its `variant`. The name of the work is the name of the song, without *(Zomboy Remix)* or *feat. Example*.
- **Whoever made a remix** is one of its `performers`, next to whoever it is a remix of.
- A single with one song is a recording with one track, like any other.
- If you don't know who wrote a song, its `composer` is `unknown`. Whoever performs it often did, but not always.

```yaml
recordings:
  R14:
    name: Lines in Wax
    album_artist: Flux Pavilion
    released: 2010
    mb: none
    recorded: 2010
    performers: Flux Pavilion
    tags: EP
    tracks:
      S21: W15
      S22: {plays: W15, performers: Doctor P, variant: remix}
```

## The rest

- Discs of one set that have different years on them are still one recording.
- `tags` say what else sets something apart: *excerpt*, *christmas*, *commentary*.
  On a track: `S9: {plays: none, tags: commentary}`. A lecture about an opera does not play the opera.
  Add *needs review*, with a note under `notes`, if something important is in doubt.
- Names of people and groups: the usual full name, in English for groups (*Berlin Philharmonic*),
  spelled right however the file spells it.
- `groups`, at the top of a page, says which of the names on it are groups. All others are people:
  `groups: [Berlin Philharmonic, The Beatles]`. Once is enough for all pages.
- `skipped` is for a song that isn't worth having, with the reason: `S9: Four seconds of silence.`
- Quote a name with a colon, a comma or `#` in it: `W1.1: "Act I: Prelude"`.

The types are: concerto, song, overture, prelude, suite, rhapsody, march, variations, cycle, film
score, symphony, opera, sonata, quartet, sextet, trio sonata, cantata, oratorio, mass, motet,
fugue, toccata, chorale, scherzo, nocturne, étude, symphonic poem, ballet, invention, string
quartet, string sextet, song cycle, requiem, lied. Leave `type` out if none fits.

The periods are: medieval, renaissance, baroque, classical, romantic, late romantic, modern.
