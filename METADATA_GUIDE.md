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
page 1, its tracks play `W7` again, with no need to describe `W7` twice. You can go back and change an earlier page.
If an album goes on over two pages, the second page has only the rest of its tracks: `R3: {tracks: {S31: W9.4}}`, or `R3: {tracks: {R3.2: {tracks: {S31: W9.4}}}}` in a part.
A work can't go on like that: add its other parts where it is described.

Then run `./check`, and put right what it finds. **You are finished when every song on every page has its place, `./check` has no errors,
and you have looked at the rest of what it says.** The work is good when a collector reading it would learn something
true about every piece, and find nothing to correct.

## What you have

Everything is in one folder. You need nothing from outside it, and there is no web to search:

| | |
|---|---|
| `songs/01.txt`, ... | The songs to describe, by album. |
| `batch/` | Where your pages go. |
| `./check` | Reads all your pages so far, and says what is wrong. It changes nothing, so run it as often as you like. `./check --show` also prints each song next to what you say it plays. `./check --partial` doesn't mind the songs that you haven't got to yet. |
| `./lookup` | Searches [MusicBrainz](#looking-things-up), an encyclopedia of recorded music. |

**A page of songs** looks like this:

```
ALBUM Night Train
      mb  releases called Night Train by The Oscar Peterson Trio: mb 337412 (1963, 11 tracks), mb 270996 (1997, 17 tracks)
  album credit, artist: Oscar Peterson
  file tag year: 1963
  S1  C Jam Blues  (3:26)  [composer: Duke Ellington]
      mb  work, mb 9150991: “C” Jam Blues: composer: Barney Bigard, Duke Ellington (1942); earliest release 1942; 339 recordings
  (track 2 of the album isn't in the library)
  S2  Georgia on My Mind  (3:46)
```

- What the file says of every song on the album is under its name. What it says of one song is in `[brackets]`.
- Songs are in the order of the album, by disc and by track.
- Lines that start with `mb` are what MusicBrainz has. A script found these by title and name, so now and then one is a different piece with
  the same title, or another edition.
- A year in brackets after the writers of a work is when they wrote it, and one after a release is when it came out.
- A line may say that the library has other songs of the album that are not yours to describe. They aren't missing.

**What `./check` says** is of three kinds:

- **error**: a mistake in the form, or something left out that is always asked. All of these have to go.
- **warning**: something odd, such as a recording from before the work was written. Look at each. If you were right, leave it.
- **open**: the questions that you answered with `unknown`, by field, and what they are about. Have another try at them. What nobody can tell stays `unknown`.

## What happens to your pages

It helps to know what your answers turn into:

1. **`./check` rehearses the import.** It turns your YAML into rows of a database, on a copy that it throws away. So whatever passes it can be imported.
2. **Others are describing other songs at the same time.** The library is cut into batches of about 60 songs, and an album is never split. You can't see
   the others' work, and don't need to: your `W1` and `R1` are yours alone.
3. **A script puts all the batches together.** Two works become one if they have the same `mb`, or the same name, composer and arranger, unless their opus or catalog numbers differ. Songs
   are also compared by title, writers and performers. If two batches disagree on a work, the one with the most parts is kept, and a person is told. Two albums become one if they have the same `mb`. People are matched by their names.
   So a right `mb`, the usual name of a piece and full names of people are worth your care: they are how *Tosca* in your batch meets *Tosca* in another.
4. **A person reviews it, and it is imported.** The importer works out what follows from the rest: how names sort, which tags are new, who somebody is in
   MusicBrainz, how long a track is, and what to call a recording that has no name. You needn't write any of that.
5. **The app shows it.** The library's owner opens a work, sees who wrote it, and chooses between all the recordings of it.

## How the library is built

There are two things to describe, and each is a tree.

**A work** (`W1`, `W2`, ...) is what was written: *Tosca*, or *How High the Moon*. It exists
if nobody ever plays it. It has a composer, a year, words by somebody. If it has acts, scenes or
movements, they are its parts, numbered like a table of contents: `W1.2` is the second part of `W1`,
and `W1.2.1` is the first part of that.

**A recording** (`R1`, `R2`, ...) is what was recorded: an album, a set, or a single song. It has
tracks, each of which is one of the songs, `S1`. If the tracks fall into groups, such as two symphonies by two
orchestras, each group is a part of the recording, `R1.1`.

**Tracks join the two.** Each track says which work, or which part of one, it plays:

```
W1  Symphony No. 5          R1  Beethoven: Symphonies 5 & 7
  W1.1  Allegro con brio  <---  S1
  W1.2  Andante con moto  <---  S2
```

A work is described once, however many recordings play it. That is what the library is for: the page of a work lists **every performance of it**.
Nobody writes down what a performance is. The app works it out:

> A performance of a work is all the tracks that play some of it, and are **right under the same recording, or the same part of one**.

So the four movements of a symphony on four tracks are one performance, as they should be. But if a disc has a song and its remix, or
the same symphony twice, each version needs a part of its own, or the app takes them for one performance:

```
W15  Lines in Wax           R14  Lines in Wax (EP)
        <-------------------       R14.1  S21
        <-------------------       R14.2  S22, a remix
```

Now the page of the song shows both versions to choose from, and the page of the record has them one after the other.

**What you say of a thing also goes for all that is in it.** The composer of an opera is the composer of its scenes, and the conductor of
an album conducts all its tracks. So say it once, as high up as it is true:

- **On a recording, names and tags add up.** If the album has an orchestra and one track has a soloist, that track has both. There is no way to take a name
  back lower down. A drummer who is on nine tracks out of ten doesn't go on the album, but on those nine.
- **On a work, the closest answer counts.** If a song cycle has three poets, and one song says who wrote its words, that song has only that poet.
- **Of a date, the closest counts too.** An album `recorded` in 1966 can have a track that says 1965.
- **What is about the album as an object stays there**: its `name`, `album_artist`, `released` and `mb`, and whether it is an *album* or a *single*.

## Looking things up

You have a copy of **MusicBrainz**, an encyclopedia of recorded music written by volunteers: two million
works and their authors, and who played on which recording. Use it as you would a reference book on the
shelf: to fill in what you do not know, and to check what you are not sure of. It is strong on who wrote
the music and the words, on the parts of classical works, and on casts. It rarely says when a work was
composed. It has mistakes and gaps, so weigh it against what you know. What it has on each song is already on the pages, on the lines that start with `mb`.

`./lookup` searches it, by name. Case, accents and punctuation do not matter. The person is optional.

```
./lookup work "How High the Moon"              who wrote it, its main parts, its earliest recording
./lookup work Tosca Puccini                    the same, only by that person
./lookup parts Tosca Puccini                   every act, scene and aria
./lookup recording "Vissi d'arte" Callas       who performed it and when
./lookup release Tosca "de Sabata"             a whole album: its cast, when it was recorded, and its other editions
./lookup tracks Tosca "de Sabata"              the album's tracks, and who plays on which
```

Each answer starts with a line like `WORK Tosca [Opera]  mb 12575323`. The number after `mb` is what goes in the field `mb`.
It prints names as their owners write them. Give those in another alphabet the way they are usually written in English: *Igor Stravinsky*.

Ask many things at once with `./lookup -`, a line for each:

```
./lookup - <<END
work | How High the Moon
work | Tosca | Puccini
release | Tosca | de Sabata
END
```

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
    name: Tosca (Highlights)
    album_artist: [Maria Callas, Giuseppe Di Stefano, Tito Gobbi, Victor de Sabata]
    released: 1997
    mb: none
    recorded: 1953
    conductor: Victor de Sabata
    vocalists: [Maria Callas, Giuseppe Di Stefano, Tito Gobbi]
    performers: La Scala Orchestra
    tags: [album, excerpt]
    tracks:
      S1: W1.1
      S2: W1.1
      S3: W1.2
  R2:
    recorded: 1960
    vocalists: Ella Fitzgerald
    genre: jazz
    variant: [standard, live]
    tracks:
      S4: W2
  R3:
    recorded: 1951
    soloists: Les Paul
    vocalists: Mary Ford
    genre: pop
    variant: standard
    notes:
      recorded: Originally 2003, corrected to 1951 on import
    tracks:
      S5: W2
```

Look at what the answer knows that the songs don't say: who wrote the words of *Tosca*, that *Vissi
d'arte* is in Act II, who wrote *How High the Moon* at all, and that 1997 and
2003 are when discs came out. The lookup knows of no album called *Jazz Favorites* with Ella Fitzgerald and Les Paul on it: it is a name that somebody
made up to file things under, and the two songs have nothing to do with each other. So they are recordings by themselves. They have no `name`, `album_artist`, `released` or `mb`, which are
only for records.

## The shape of a page

A page has these at the top, and nothing else. Leave out what you don't need:

| | |
|---|---|
| `about` | One line on what the page is about, for whoever reviews it. |
| `groups` | Which of the names on the page are groups, such as orchestras and bands. All others are people. Once is enough for all pages. |
| `shared` | What you want to write [only once](#saying-something-once). |
| `works` | `W1`, `W2`, ... |
| `recordings` | `R1`, `R2`, ... |
| `skipped` | Songs that aren't worth having, with the reason: `skipped: {S9: Four seconds of silence.}` That also goes for a second copy of a track. |

Every song is on one track, or in `skipped`.

**An answer can be** a name, a list of names, `none` or `unknown`. `none` means that there isn't any: no words, no entry in MusicBrainz. `unknown` means that
there must be one, but you have thought about it, looked it up, and still can't tell. If you leave a field out, you say nothing about it. That is
fine for most fields. These are always asked:

| Of | |
|---|---|
| every work, but not its parts | `composer`, `librettist`, `composed`, `mb` |
| every track that plays something | `recorded`, on the track or on what it is in |
| every opera on a recording | `vocalists`: the cast |
| every record with a `name` | `mb`, `released` and `album_artist`. Leave out the last if it is by various artists |

## What each field asks

**Of a work**

| | |
|---|---|
| `name` | What would a listener call it? *Symphony No. 5*, *Die Walküre*, *The Well-Tempered Clavier*. The name it usually goes by, in the language it was given in: *Le Sacre du printemps*. If that has another alphabet, in English: *The Queen of Spades*. Keep a number that is part of the name, as in *Piano Sonata No. 14*. The composer, opus, catalog number and key have fields of their own, and tell two sonatas of one name apart: always give them. |
| `composer` | Who wrote the music? Full names. Everyone who is credited with it, as a list: a song published as by two partners has both, whichever of them had the idea. `traditional` for a folk song or a spiritual that nobody is known to have written. |
| `librettist` | Who wrote the words, be it a lyric, a libretto or a poem? For a pop song by one person, that is the same person again. `traditional` for the Bible and the liturgy, as in a mass, with whoever wrote or chose the rest: `[traditional, Picander]` for the *St. Matthew Passion*. All the poets, if a cycle has several. If only one movement has words, name who wrote those. `none` for music without words. |
| `composed` | In what year was it finished? This is often a year or more before it was first performed, staged or recorded. A piece that was revised later is still from the year of its first version: *Rhapsody in Blue* is from 1924, whichever orchestration is played. A revision can go under `notes`. If you only know when it first came out, as for most pop songs, give that. If the year is only roughly known, give the likeliest, with a note: `notes: {composed: Around 1720}`. |
| `arranger` | Who arranged it, if this is an [arrangement](#arrangements-and-completions)? |
| `type` | What sort of piece is it? One of the types below. |
| `period` | For classical music: which period is this piece? |
| `genre` | `classical`, for a classical piece with one of these types, which other music has too: concerto, overture, prelude, suite, rhapsody, march, variations, cycle, song cycle. Also if it has no type. The other classical types already say it. |
| `tags` | *christmas*, *completion*, *needs review*. See [Tags](#tags). |
| `key`, `opus_no`, `catalog_no`, `nickname`, `instruments` | Whatever it has: `A minor`, `76/3`, `K. 387`, `Emperor`, `[violin, orchestra]`. |
| `mb` | Which entry is it in MusicBrainz? The number after `mb` in a lookup: `mb: 12575323`. It is the entry for this very piece: the whole opera, and for an arrangement the arrangement's own. `none` if there isn't one. The entry may be for a later version, with that version's year on it: `composed` is still about the first. |
| `parts` | What is it divided into? See [Parts](#parts). A part can have the same fields as a work, if they are its own: its key, its catalog number, who wrote the words of one song in a cycle. |

**Of a recording**

| | |
|---|---|
| `tracks` | Which work, or which part of it, does each song play? A list, if it plays several. Name the smallest parts: a file with a whole symphony plays all of its movements. `none` for applause, talk and commentary. |
| `recorded` | When did these people play this? The **earliest** date there is, and never that of a reissue. If you don't know the session, but do know when it first came out, give that. The file's year may be either, or when a reissue came out, or even when the piece was composed. A year, or `1953-08` if you know the month. If it took years, the first. |
| `conductor` | Who conducted? |
| `vocalists` | Who sings, out in front? The singer of a song, the cast of an opera: their names are enough. Beware of the credit on a box of operas, which has the singers of all of them: name only who sings in this one. A group that sings out in front, such as the Swingle Singers, goes here too. If a disc has only the orchestra's part of an opera, such as its overture, write `none`. |
| `soloists` | Who plays out in front, without singing? The pianist of a recital, a concerto's violinist, both players of a violin sonata, a saxophonist who leads the band. A singer who also plays out in front is both. It can be a group, such as a quartet that plays with an orchestra. |
| `performers` | Who else is it by? The orchestra, the choir, a quartet that plays by itself, a band, the pianist who accompanies a singer, whoever produced an electronic track. In [jazz](#jazz), also every other player. Of a band, name the band and not its members, except a singer or guest who is credited by name. |
| `variant` | How does this differ from the usual recording of the work? See [Variants](#variants). |
| `genre` | `jazz`, `pop` or `rock`, whichever is nearest. A singer of standards with a band, such as Frank Sinatra, is `jazz`. Electronic music and soul are `pop`. Leave it out for classical music, where the work says it. |
| `tags` | What sort of record it is, and whatever else sets it apart. See [Tags](#tags). |

Each person or group is only in the closest of `conductor`, `vocalists`, `soloists` and `performers`, or in both of two that are true: Louis Armstrong sings and plays.

All of these can also be said of one track, or of a [part of the album](#albums). A track with something to say is written as `S13: {plays: W10.1, soloists: Dave Grusin}`.

The next four are only for a record as it was sold, be it an album or a single:

| | |
|---|---|
| `name` | What is it called on the cover? |
| `album_artist` | Whose record is it? Whomever the cover credits, as far as the file or a lookup tells. On a classical record that is who performs it, and not the composer. A film score is its composer's. Always say, but leave it out if it is by various artists. This is not about who plays, so say that too, even if it is the same. |
| `released` | When did it come out? The **latest** date: that of the [edition we have](#which-edition), even if it is a reissue of something old. |
| `mb` | Which release is it in MusicBrainz? The number in a lookup, or `none`. |

So a 1997 CD of a session from 1959 has `recorded: 1959` and `released: 1997`. You know a great deal of music, so most of these questions you can
answer straight away.

### Notes

**Never guess what goes in a note.** A note is the fine print: a singer's role, a soloist's instrument
(`soloists: {Yo-Yo Ma: cello}`), why a date was changed. Roles and instruments are only for what the file or a lookup tells you in
so many words, even if you are sure. The name of the singer is worth having by itself, and most names have no note.

There are two ways to write one. The people in `soloists`, `vocalists` and `performers` can each have their own, after their name. Those without
one stay empty: `vocalists: {Maria Callas: Tosca, Tito Gobbi: }`. Anything else has its note under `notes`, by the field it is about:
`notes: {composed: Revised in 1919}`. A note about the whole thing is just text: `notes: Divided where the setting changes`.

If the file has a year that is neither the `recorded` nor the `released` that you give, say so under `recorded`, in these words, which
people look for later: `Originally 2003, corrected to 1951 on import`. Inside `{ }`, quote a note with a comma in it, or YAML takes it for two:
`notes: {recorded: "Originally 2003, corrected to 1951 on import"}`. A note is read on its own, long after the batch is
gone, so write *the second disc* and not *S16 to S26*.

### Tags

`tags` are for what has no field of its own. Use these, and a new one only if somebody would browse by it:

| | |
|---|---|
| *album*, *single*, *EP*, *compilation* | What sort of record it is. Every recording with a `name` has one of them. |
| *excerpt* | A record that only has a selection of a work, such as a disc of highlights. Not one of which we happen to have a few tracks. |
| *completion* | A work that its composer left unfinished, and somebody else [completed](#arrangements-and-completions). |
| *christmas* | A work for Christmas. |
| *commentary* | A track where somebody talks about the music: `S9: {plays: none, tags: commentary}`. A lecture about an opera does not play the opera. |
| *needs review* | Something important is in doubt. Say what, under `notes`. |

### Variants

`variant` is for a recording that isn't the usual one of the work. It can be a list. Leave it out if none is true, as in most classical music.

| | |
|---|---|
| *live* | There was an audience when it was recorded, in any kind of music: an opera taped at a festival is, and a studio recording isn't. |
| *standard* | A jazz standard: a song from the common repertoire, such as *Body and Soul*, that everybody plays in their own way. It goes for whoever plays it, and is never a *cover* or an *instrumental*. A piece that jazz musicians wrote and recorded for themselves isn't one on that recording. |
| *cover* | In pop and rock: somebody else's version of a song that is known by its first performer. |
| *instrumental* | In pop and rock: a version without the words that the song has. |
| *alternate take* | Another take from the same session. |
| *remix*, *radio edit*, *extended*, *acoustic* | What the record calls it. |

## Saying something once

What is the same in many places can be written once, under `shared`, and named with `&`. These are YAML's anchors. `*name` puts it
in as a value, and `<<: *name` puts in all its fields. A field written out beside `<<` wins. A name works
within its own page.

```yaml
shared:
  rh: &rh [Richard Rodgers]
  ella: &ella {recorded: 1956, vocalists: Ella Fitzgerald, performers: Buddy Bregman Orchestra, genre: jazz, variant: standard}

groups: [Buddy Bregman Orchestra]

works:
  W8: {name: Manhattan, composer: *rh, librettist: Lorenz Hart, composed: 1925, mb: 9416324, type: song}
  W9: {name: Blue Moon, composer: *rh, librettist: Lorenz Hart, composed: 1934, mb: 6072254, type: song}

recordings:
  R9: {<<: *ella, tracks: {S11: W8}}
  R10: {<<: *ella, tracks: {S12: W9}}
```

Put in it what is truly the same, such as who plays on songs that are on no album together. What differs from piece to piece,
such as who wrote it and when, is a question to ask each time.

## Parts

Parts of parts are in the same list, by number. A part is a name, or has fields if there is more to say:

```yaml
works:
  W19:
    name: Die Walküre
    composer: Richard Wagner
    librettist: Richard Wagner
    composed: 1856
    mb: 12693853
    type: opera
    period: late romantic
    parts:
      W19.1: Act I
      W19.1.1: Vorspiel
      W19.1.2: Scene 1
      W19.1.3: Scene 2
      W19.1.4: Scene 3
      W19.2: Act II
      W19.3: Act III
  W20:
    name: The Well-Tempered Clavier
    composer: Johann Sebastian Bach
    librettist: none
    composed: 1742
    mb: 9817670
    genre: classical
    period: baroque
    instruments: harpsichord
    parts:
      W20.1: {name: Book I, composed: 1722}
      W20.1.1: {name: Prelude and Fugue No. 1, key: C major, catalog_no: BWV 846}
      W20.1.2: {name: Prelude and Fugue No. 2, key: C minor, catalog_no: BWV 847}
      W20.2: Book II
      W20.2.1: {name: Prelude and Fugue No. 1, key: C major, catalog_no: BWV 870}
```

These two are cut short. Give all the parts of a work, if you are sure of them, even if no song plays some. If you aren't, give those that are played.
Number them from 1 without gaps, whichever they are: parts are matched with those of other batches by their names.

- **A track plays the smallest parts there are**, `W19.1.2` and not `W19.1`. If it plays several, list them. If a disc cuts
  a movement into several tracks, that is still one part, and they all play it. So does a track with only a bit of it.
- **Name a movement as the score does**, in the original language, without its number, even if the file or the performance has it in another: `Aria: Erbarme dich`, and not *Have mercy, Lord*; `Trauermarsch`, `Andante con moto`. Acts, scenes and books that
  have only a number are called `Act I`, `Scene 1`, `Book I`.
- **An opera** has acts, and an act has scenes. Many songs can play one scene: a song is often
  named after the line that is sung first. If each act is a single scene, as in *Tosca*, the acts are enough. An opera without numbered scenes is
  divided where the setting changes, with a note on the opera that says so. If an act has no changes and yet many tracks, its parts are the main numbers that a listener would look for,
  such as `Es gibt ein Reich` and `Großmächtige Prinzessin` in *Ariadne auf Naxos*, and what lies between belongs to the one before it. An act that is only one thing has no parts.
- **An opera in numbers**, such as those by Mozart, Handel or Rossini, has those as the parts of an act, instead of scenes: the arias, duets and finales, as a lookup or the songs name them.
- **An overture to the whole opera** is a part of its own before Act I, so Act I is then `W1.2`. So is a sung prologue. **The prelude to an act** is the first part of
  that act, before its first scene. Call it what the score does, such as `Vorspiel`.
- **A cantata, a Passion, an oratorio or a mass** has its numbers as parts: each chorus, aria and recitative, right under the work. A Passion is of the type *oratorio*.

### One work, or several?

- **A collection of short pieces is one work**, and the pieces are its parts: *Winterreise*, *The Well-Tempered Clavier*, *Catalogue d'oiseaux*, the Goldberg
  Variations. So is a set of piano pieces that is known as one: *Kinderszenen*, Schubert's Impromptus op. 90.
  The words, the date, the catalog number and the `mb` of each song in a cycle go on its part.
- **Complete works that were only published together are works of their own**, because they have movements themselves: the six quartets of op. 18 are six works, with
  `opus_no: 18/1` to `18/6`. So are the Brandenburg Concertos, the Cello Suites, and the operas of the *Ring*.
- **A song that is in no cycle is a work of its own**, even if it was published together with others. *Du bist die Ruh* is a work with `opus_no: 59/3`, and not a part of an op. 59. So is a short piece.
- **A song from a musical, a film or an opera is a work of its own when jazz or pop musicians play it**: *Summertime*, *My Favorite Things*. On a recording of the
  opera itself, or of an aria by a classical singer, the track plays a part of the opera.
- Such a collection has another level only if it is itself in books that stand by themselves, like the *Clavier*. *Catalogue d'oiseaux* is thirteen pieces, and not seven books of pieces.

### Arrangements and completions

- **An arrangement is a work of its own**, even by the same composer: *L'Ascension (organ)*, Ravel's *Pictures at an Exhibition*, Liszt's transcriptions of Schubert.
  It is an arrangement if somebody wrote it down for other forces than the original. Put what it is for in the name, if the name is the same: *(organ)*. Its `composer` is still whoever wrote the music in the first
  place, its `arranger` whoever arranged it, and `composed` is when that was. It has its own parts.
- **A completion is a work of its own** too, as somebody composed new music for it: Süssmayr's of Mozart's Requiem, Payne's of Elgar's Third Symphony, Cooke's of Mahler's Tenth. Its
  `composer` is both of them, `composed` is when it was completed, and it is tagged *completion*.
- **It is still the same work** if the composer revised it, if it is merely played on another instrument, such as Bach on the piano, or if somebody orchestrated it for its first
  performances: *Rhapsody in Blue* is from 1924, whichever orchestration is played.
- **A jazz or pop performance** of a song isn't an arrangement. It plays the song.

## Albums

An album is a disc, set or record as it was sold. The songs' own album may be that, or a name somebody
made up to file things under: *Messiaen, Organ works*. Which release did these songs come out on?
Its title, performers and tracks tell you. If there was such a release, it is one recording, with its tracks in order, even if we have only a few of them.
If these songs were never sold together, each work is a recording of its own, without a `name`.

How to tell? A name such as *Messiaen, Organ works*, of a composer and a sort of music, is a label that somebody made up, though the songs under it may well be one
disc, or several. A name that reads like a title, with tracks that fit together, is real, even if the lookup doesn't have it: then `mb` is `none`. Look for the
release among those by the same performers. If you can't find it, each work is a recording of its own. So is a single song from an album, filed under a made-up name.

A box set is one recording too, as it was sold. Its discs are no parts: only what the next paragraphs say makes a part.

**Say each thing as high up as it is true of all that is below, and only there.** Most albums are by the same people
throughout, and need nothing on their tracks. If the tracks differ, say so on the tracks. Remember that names add up:

```yaml
recordings:
  R11:
    name: The Firm
    album_artist: Dave Grusin
    released: 1993
    mb: none
    recorded: 1993
    tags: album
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
    album_artist: [Simon Rattle, City of Birmingham Symphony Orchestra]
    released: 1987
    mb: 366370
    tags: album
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

Two performances of one work on one album need parts to keep them apart, even by the same people, and even if each is only one track. So do two arias from *Tosca* by two singers.
If a record is all versions of one song, each is a part. If an album has a few alternate takes at the end, its usual tracks stay as they are, and only the others go in a part. One part can hold the alternate takes of several songs, if it has no more than one of each.
That is because of [how the app finds performances](#how-the-library-is-built). Discs, acts and works need no parts of their own if the same people play.

**A track that we don't have** can still have its place on the album. It is numbered `M1`, `M2` and so on, through all the pages,
and stands where it belongs among the others:

```yaml
recordings:
  R13:
    name: Night Train
    album_artist: Oscar Peterson
    released: 1963
    mb: 337412
    recorded: 1962
    soloists: {Oscar Peterson: piano}
    performers: {Ray Brown: double bass, Ed Thigpen: drums}
    genre: jazz
    tags: album
    tracks:
      S23: W16
      M1: {name: Georgia on My Mind, plays: W17}
      S24: W18
```

Add one only if something shows that it exists: the release that you give as `mb` has it (`./lookup tracks` lists them all), or the page
says that a track number isn't in the library. Give its `name` only from that release, and never guess it. What it `plays` may be a work that is on
these pages, such as the third movement of a symphony of which we have the other three. Don't describe a new work just for a missing track. If
nothing is known but that it exists, write `M1: unknown`. This is for an album of which we have at least half. Don't list what is
missing if we have only a few of its songs, or if the release may be another edition than ours.

### Which edition?

An album is often sold again and again. `mb` and `released` are about the edition that we have. If the file's year and number of tracks fit one, it is that one.

If you can't tell, `released` is the file's year, and `mb` the edition with our tracks that is nearest to it. Say so in these words:
`notes: {released: "Year from the file, as the edition isn't certain"}`. If the file has no year for the album, or a different one for every song, take the latest edition, and say
`notes: {released: "Year of the latest edition, as ours isn't certain"}`.

## Jazz

Who plays matters as much in jazz as what is played. The leader is the `soloists`, or the `vocalists` if they sing. **Everyone else who is named
is one of the `performers`**, each by name, and so is the band, if it has a name of its own that isn't just the leader's: *The Modern Jazz Quartet*, but not *The Oscar Peterson Trio*. Take the names from the file, a lookup, or what you know for certain of that
session, and don't fill up a line-up by guessing. If the file or a lookup says what somebody plays, put it in their note, as in
*Night Train* [above](#albums): `performers: {Ray Brown: double bass, Ed Thigpen: drums}`.

If the players change from track to track, say so on the tracks, or make each session a part of the album. `./lookup tracks` says who plays on which. Look there before you
leave a line-up out: naming only the leader of a jam session leaves out most of the music.

## Pop, and whatever is like it

In pop, rock and electronic music, people listen to a record, and seldom ask who else has recorded the song. The same works and recordings
hold it:

- **Each release is a recording**: the single, the album, the deluxe edition of the album. Say which it is under `tags`:
  *album*, *single*, *EP* or *compilation*.
- **Each song is a work**, of the type *song*, with words or without. It is there once, however many releases it is on. Their tracks all
  play it.
- **Every version of a song plays that one work**: the remix, the instrumental, the live recording and somebody else's cover.
  What sets it apart is its `variant`. If two versions are on one record, each is a [part](#albums) of it. The name of the work is the name of the song, without *(Zomboy Remix)* or *feat. Example*.
- **Whoever made a remix** is one of its `performers`. Whoever it is a remix of is too, from the record if they are on all of it.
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
    genre: pop
    tags: EP
    tracks:
      R14.1:
        tracks: {S21: W15}
      R14.2:
        performers: Doctor P
        variant: remix
        tracks: {S22: W15}
```

## The rest

- Discs of one set that have different years on them are still one recording.
- Names of people and groups: the usual full name, in English for groups (*Berlin Philharmonic*),
  spelled right however the file spells it. If a name has several spellings, use the lookup's.
- `groups`, at the top of a page, says which of the names on it are groups. All others are people:
  `groups: [Berlin Philharmonic, The Beatles]`. Once is enough for all pages.
- Applause, talk, comedy and whatever else isn't music play `none`.
- A title may be garbled, or name only the first words that are sung. Think of what the performer, the composer and the rest of the disc make likely, and look for that.
- If you still can't tell what a piece is, describe it by the title that the file has, with what you don't know as `unknown`, and tag it *needs review*.
- Quote a name with a colon, a comma or `#` in it: `W7.4: "Aria: Erbarme dich"`.

The types are: concerto, song, overture, prelude, suite, rhapsody, march, variations, cycle, film
score, symphony, opera, sonata, quartet, sextet, trio sonata, cantata, oratorio, mass, motet,
fugue, toccata, chorale, scherzo, nocturne, étude, symphonic poem, ballet, invention, string
quartet, string sextet, song cycle, requiem, lied. A jazz or pop tune without words is a *song* too. An art song by a classical
composer is a *lied*, in any language. Of two that fit, take the narrower: *string quartet*, and not *quartet*. Leave `type` out if none fits.

The periods are: medieval, renaissance, baroque, classical, romantic, late romantic, modern. The last goes on until today.
Beethoven is classical, Schubert romantic, Mahler and Strauss late romantic, Debussy modern.
