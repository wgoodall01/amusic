# Describing music for amusic

amusic is a music library for people who care what they are listening to. An ordinary player has
a list of files with an artist and a title. amusic knows the **music**: that a file is the third
scene of an act of an opera, who wrote it, who wrote the words and when, and that another file,
thirty years younger, is the same scene sung by other people. Its owner browses by composer, by
work, by decade, and compares performances.

You are given songs from somebody's old iTunes library. The labels on them are what a CD ripper or
a hurried person typed: short, inconsistent, sometimes wrong, and silent about most of what matters.
Your task is to find out **which music each of them is**, and to write down what is true of that music.

Two things matter more than all others:

- **[Write down only what you have confirmed](#only-what-you-have-confirmed).** What you remember about music tells you where to look. It is never itself an answer, except for [when a work was composed](#composed), and then with a note.
- **Write every page by hand**, the way a careful cataloguer would. Don't generate it with a script, or translate the song list with patterns
  and lookup tables: each answer is a judgement about one piece of music, and a script can only repeat what the labels say.

This guide has five sections:

| | |
|---|---|
| [Platform](#platform) | How amusic stores music, and what it does with it. |
| [Attributes](#attributes) | What each field means, and the rules for it. |
| [Tagging Process](#tagging-process) | How the songs get to you, how to write your answers, and what happens to them. |
| [External Data](#external-data) | What counts as a source, and how to use MusicBrainz. |
| [Examples](#examples) | Whole pages, and the difficult cases. |

## Platform

### Works and recordings

A library has two sorts of things, and each is a tree.

**A work** (`W1`, `W2`, ...) is what was written: *Tosca*, or *Cry Me a River*. It exists even
if nobody ever plays it. It has a composer, a year, and words by somebody. If it has acts, scenes or
movements, they are its parts, numbered like a table of contents: `W1.2` is the second part of `W1`,
and `W1.2.1` is the first part of that.

**A recording** (`R1`, `R2`, ...) is what was recorded: an album, a set, or a single song. It has
**tracks**, each of which is one of the songs, `S1`. If the tracks fall into groups, such as two symphonies by two
orchestras, each group is a part of the recording, `R1.1`, with tracks of its own.

A track may also be **missing**: it is on the album, but the library has no file of it. It is numbered `M1`.

### What a track plays

Tracks join the two trees. Each says which work, or which part of one, it plays. It can play several, or none.

```
W1  Symphony No. 1               R1  Kalinnikov: Symphonies 1 & 2
  W1.1  Allegro moderato      <---  S1
  W1.2  Andante commodamente  <---  S2
```

A work is described once, however many recordings play it. That is what the library is for.

### Performances

Nobody writes down what a performance is. The app works it out:

> A performance of a work is all the tracks that play some of it, and are **right under the same recording, or the same part of one**.

So the four movements of a symphony on four tracks are one performance, as they should be. But if a disc has a song and its remix, or
the same symphony twice, each version needs a part of its own, or the app takes them for one performance:

```
W15  Lines in Wax           R14  Lines in Wax (EP)
        <-------------------       R14.1  S21
        <-------------------       R14.2  S22, a remix
```

### What the owner sees

Works and recordings have separate screens, and each shows a thing **with all that is below it, however deep**:

- **The page of a work** has the work and all its parts, as a tree, and every performance of it to choose from. A part has a page too, with the parts below it.
- **The page of a recording** has the recording, all its parts, and all their tracks in order, each with what it plays. A part of a recording and a single track have a page too.

So whatever you put in a tree is seen from both sides. In the picture above, the page of the song shows two versions to choose from, and the page of the record has them one after the other.
There are also lists of all works, recordings, composers and tags, to browse and to search.

### Attributes and tags

What is known of a work or a recording is written on it in two ways:

- **An attribute** has a name and a value: `composed: 1900`. The value is a date, a text, or a person or group. Some attributes can have several values, such as `composer`, and others only one, such as `recorded`.
- **A tag** has no name of its own. It just holds: *Opera*, *Jazz*, *Live*. Tags come in kinds, such as `type`, `genre`, `period`, `key`, `instrument` and `variant`, and some have none.
  Its name is in title case, whatever its kind: *String Quartet*, *Late Romantic*, *D Major*, *F-sharp Minor*. Only people and groups are written as they write themselves, such as *eden ahbez*.

Either can have a **note**, which the app shows beside it. People and groups are tags too, so each is there once, with a page that has all that they wrote and played.
[Attributes](#attributes) goes through them one by one, and says which tags there are.

### Inheritance

**What you say of a thing also goes for all that is in it.** The composer of an opera is the composer of its scenes, and the conductor of
an album conducts all its tracks. So say each thing once, as high up as it is true of all that is below, and no higher.

- **On a recording, names and tags add up.** If the album has an orchestra and one track has a soloist, that track has both. There is no way to take a name
  back lower down. A drummer who is on nine tracks out of ten doesn't go on the album, but on those nine.
- **On a work, the closest answer counts.** If a song cycle has three poets, and one song says who wrote its words, that song has only that poet.
- **Of a date, the closest counts, on both.** An album `recorded` in 1966 can have a track that says 1965.
- **Some things stay where they are**, because they are about the thing itself: `name`, `album_artist`, `mb`, `nickname`, `opus_no`, `catalog_no`, `key`, `type`, and whether a record is an *Album* or a *Single*.

## Attributes

Each of these is a field in your pages. **An answer can be** a value, a list of values, `none` or `unknown`:

- `none` means that there isn't any: no words, no entry in MusicBrainz.
- `unknown` means that there must be one, but you have looked, and [no source](#only-what-you-have-confirmed) tells.
- If you leave a field out, you say nothing about it. That is fine for most fields. These are always asked:

| Of | |
|---|---|
| every work, but not its parts | `composer`, `librettist`, `composed`, `mb` |
| every track that plays something | `recorded`, on the track or on what it is in |
| every opera on a recording | `vocalists`: the cast |
| every record with a `name` | `mb`, `released` and `album_artist`. Leave out the last if it is by various artists |

### Of a work

#### `name`

What would a listener call it? The name it usually goes by, in the language it was given in. If that has another alphabet, in English. Keep a number that is part of the name, as in *Piano Sonata No. 14*.
The composer, opus, catalog number and key have fields of their own, and tell two sonatas of one name apart, so give them whenever a source has them.

#### `composer`

Who wrote the music? Everyone who is credited with it, as a list: a song published as by two partners has both, whichever of them had the idea.
`traditional` for a folk song or a spiritual that nobody is known to have written. Whoever performs a pop song often wrote it, but not always.
If somebody else has worked on the piece, it depends on [what they did](#arrangements-and-completions):

| The piece is | `composer` | `arranger` |
|---|---|---|
| an arrangement, a transcription or an orchestration | whoever wrote the original | whoever arranged it |
| a completion of something unfinished | both: whoever began it, and whoever completed it | |
| a new piece on somebody's themes, such as variations, a fantasy or a paraphrase | whoever wrote the new piece | |

#### `librettist`

Who wrote the words, be it a lyric, a libretto or a poem? For a pop song by one person, that is the same person again. If a source only credits a *writer*, that is both the composer and the librettist.
`traditional` for the Bible and the liturgy, as in a mass. If only some of the words are from there, list `traditional` and whoever wrote the rest. All the poets, if a cycle has several, and on each song its own.
If only one movement has words, name who wrote those. `none` for music without words, such as a tune that a jazz band wrote to play.

#### `arranger`

Who arranged, transcribed or orchestrated it, if this is an [arrangement](#arrangements-and-completions)? The `composer` is still whoever wrote the original, so an arrangement always has both.

#### `composed`

In what year was it finished? This is often a year or more before it was first performed, staged or recorded. A piece that was revised later is still from the year of its
first version, and the revision can go in a note. If a source gives a year only roughly, take it, with a note: `notes: {composed: Around 1720}`.

If no source says when it was written:

- **For a song in jazz or pop**, give the year that a recording of it first came out: the earliest **by anybody**, which is `first_release` in MusicBrainz. That isn't the year of the recording that you have, unless it was the first.
  If you know that the song is older than that, or that this year can't be right, do as for classical music.
- **For classical music**, a first release says nothing. If you remember the year, give it, with this note, in these words: `notes: {composed: "AI suggestion, may be inaccurate"}`. If the note says something else too, put these words last.
- **If you don't remember it either**, it is `unknown`. Don't work out a year from the composer's life.

This is the only field that you may fill from memory. `./check` looks for every year in the work's own entry and in the files. If it is in neither, there has to be a note: the one above, or where you found it, as in `notes: {composed: Year of its first recording}`.

#### `type`

What sort of piece is it? One of these:

> Concerto, Song, Overture, Prelude, Suite, Rhapsody, March, Variations, Cycle, Film
> Score, Symphony, Opera, Sonata, Quartet, Sextet, Trio Sonata, Cantata, Oratorio, Mass, Motet,
> Fugue, Toccata, Chorale, Scherzo, Nocturne, Étude, Symphonic Poem, Ballet, Invention, String
> Quartet, String Sextet, Song Cycle, Requiem, Lied

A jazz or pop tune is a *Song*, with words or without. An art song by a classical composer is a *Lied*, in any language. A Passion is an *Oratorio*. Of two that fit, take the narrower: *String Quartet*, and not *Quartet*.
Leave it out if none fits.

#### `period`

For classical music, which period is this piece? *Medieval*, *Renaissance*, *Baroque*, *Classical*, *Romantic*, *Late Romantic* or *Modern*. The last goes on until today.
Go by the style that its composer is known for, and give all of their pieces the same, so that they stay together. For those on a border we have settled it: Beethoven is *Classical*, Schubert
*Romantic*, Mahler and Strauss *Late Romantic*, Debussy *Modern*.

#### `genre`

Of a work, only ever `Classical`. Write it for a classical piece that has no type, or one that other music has too: *Concerto*, *Overture*, *Prelude*, *Suite*, *Rhapsody*, *March*, *Variations*, *Cycle*, *Song Cycle*. The other classical types already say it.
[Of a recording](#genre-of-a-recording), it is something else.

#### `key`, `opus_no`, `catalog_no`, `nickname`, `instruments`

Whatever it has: `A Minor`, `1/3`, `B. 47`, `Little Suite`, `[Violin, Orchestra]`.

#### `mb` of a work

Which entry is it in MusicBrainz? See [the ID attributes](#the-id-attributes). It is the entry for this very piece: the whole opera, and for an arrangement the arrangement's own.
The entry may be for a later version, with that version's year on it: `composed` is still about the first.

#### `parts`

What is it divided into? See [the parts of a work](#the-parts-of-a-work). A part can have the same fields as a work, if they are its own.

### Of a recording

These can be said of a recording, of a part of one, or of a single track. A track with something to say is written as `S13: {plays: W10.1, soloists: Gerry Mulligan}`.

Each person or group is only in the closest of `conductor`, `vocalists`, `soloists` and `performers`, or in both of two that are true, for somebody who sings and plays.

#### `tracks`, and what each `plays`

Which work, or which part of it, does each song play? A list, if it plays several. Name the smallest parts: a file with a whole symphony plays all of its movements.
`none` for applause, talk, comedy and whatever else isn't music.

#### `recorded`

When did these people play this? The **earliest** date there is, and never that of a reissue. If no source has the session, but one has when it first came out, give that.
A date in MusicBrainz can be that of a reissue too. Suspect it if it is long after the other tracks of the album, after the years that the album's title gives, or after a player had died. Then look for
another entry of the same recording. If none has a date that can be true, it is `unknown`.
The file's year may be either, or when a reissue came out, or even when the piece was composed. A year, or `1953-08` if a source has the month. If it took years, the first.

#### `conductor`

Who conducted?

#### `vocalists`

Who sings, out in front? The singer of a song, or the cast of an opera. Beware of the credit on a box of operas, which has the singers of all of them:
name only who sings in this one. A vocal group that sings out in front goes here too. If a disc has only the orchestra's part of an opera, such as its overture, write `none`.

#### `soloists`

Who plays out in front, without singing? The pianist of a recital, a concerto's violinist, both players of a violin sonata, the leader of a jazz band. A singer who also plays out in front is both.
It can be a group, such as a quartet that plays with an orchestra.

#### `performers`

Who else is it by? The orchestra, the choir, a quartet that plays by itself, a band, the pianist who accompanies a singer, whoever produced an electronic track or made a remix.
In [jazz](#jazz), also every other player. Of a pop or rock band, name the band and not its members, except a singer or guest who is credited by name.

#### `variant`

How does this differ from the usual recording of the work? It can be a list. Leave it out if none is true, as in most classical music.

| | |
|---|---|
| *Live* | There was an audience when it was recorded, in any kind of music: an opera taped at a festival is, and a studio recording isn't. |
| *Standard* | A jazz standard: a song from the common repertoire that everybody plays in their own way. It goes for whoever plays it, and is never a *Cover* or an *Instrumental*. A piece that jazz musicians wrote and recorded for themselves isn't one on that recording. |
| *Cover* | In pop and rock: somebody else's version of a song that is known by its first performer. |
| *Instrumental* | In pop and rock: a version without the words that the song has. |
| *Alternate Take* | Another take from the same session. |
| *Remix*, *Radio Edit*, *Extended*, *Acoustic* | What the record calls it. |

#### `genre` of a recording

`Jazz`, `Pop` or `Rock`, whichever is nearest. An album by one artist has one, said once of the whole, even if the files differ. Electronic music and soul are `Pop`. A singer of standards with a jazz or dance band is `Jazz`. Leave it out for classical music, where the work says it.

### Of a record

The next four are only for a record as it was sold, be it an album or a single. See [albums](#albums).

#### `name`

What is it called on the cover?

#### `album_artist`

Whose record is it? Whomever the cover credits, as far as the file or MusicBrainz tells. On a classical record that is who performs it, and not the composer. A film score is its composer's.
Always say, but leave it out if it is by various artists. This is not about who plays, so say that too, even if it is the same.

#### `released`

When did it come out? The **latest** date: that of the edition we have, even if it is a reissue of something old. An album is often sold again and again:

- If the file's year and number of tracks fit one edition, it is that one.
- If you can't tell, `released` is the file's year, and `mb` the edition with our tracks that is nearest to it. Say so in these words:
  `notes: {released: "Year from the file, as the edition isn't certain"}`.
- If the file has no year for the album, or a different one for every song, take the latest edition, and say
  `notes: {released: "Year of the latest edition, as ours isn't certain"}`.

So a 1997 CD of a session from 1959 has `recorded: 1959` and `released: 1997`.

#### `mb` of a record

Which release is it in MusicBrainz? See [the ID attributes](#the-id-attributes).

### Of either

#### `tags`

For what has no field of its own. Use these, and a new one only if somebody would browse by it:

| | |
|---|---|
| *Album*, *Single*, *EP*, *Compilation* | What sort of record it is. Every recording with a `name` has one of them. |
| *Excerpt* | A record that only has a selection of a work, such as a disc of highlights. Not one of which we happen to have a few tracks. |
| *Completion* | A work that its composer left unfinished, and somebody else [completed](#arrangements-and-completions). |
| *Christmas* | A work for Christmas. |
| *Commentary* | A track where somebody talks about the music: `S9: {plays: none, tags: Commentary}`. A lecture about an opera does not play the opera. |
| *Needs Review* | Something important is in doubt. Say what, in a note: `notes: {tags: The title is garbled}`. |

#### `notes`

A note is the fine print: a singer's role, a soloist's instrument, why a date was changed. Most names have none.

- The people in `soloists`, `vocalists` and `performers` can each have their own, after their name. Those without one stay empty: `vocalists: {Maria Callas: Tosca, Tito Gobbi: }`.
- Anything else has its note under `notes`, by the field it is about: `notes: {composed: Revised in 1919}`.
- A note about the whole thing is just text: `notes: Divided where the setting changes`.

If the file has a year that is neither the `recorded` nor the `released` that you give, say so under `recorded`, in these words, which
people look for later: `Originally 2003, corrected to 1951 on import`. A note is read on its own, long after the batch is
gone, so write *the second disc* and not *S16 to S26*.

#### People and groups

The usual full name, in English for groups (*Berlin Philharmonic*), spelled right however the file spells it. If a name has several spellings, use MusicBrainz's. It
has names as their owners write them, so give those in another alphabet the way they are usually written in English: *Igor Stravinsky*.
Name a group the same way every time, with *The* if MusicBrainz has it. `groups`, at the top of a page, says which of the names are groups. All others are people. Once is enough for all pages.

## Tagging Process

### 1. The library is split

A script cuts the library into **batches** of up to 128 songs, of whole albums. Each batch goes to one agent, and many work at the same time. You are one of them.
You can't see the work of other batches, and don't need to: your `W1` and `R1` are yours alone.

A composer with more songs than that is one batch for a **chain** of agents, one after the other. Each describes the next few pages of the same document. If you are in a chain, the task says so. Then:

- **What the agents before you wrote is in `batch/`,** and the task lists their works, albums and names. A work that is there already is there for you too: your tracks play `W12.3`, and you don't describe `W12` again.
  To see its parts, look in the files: `grep -n -A30 '^  W12:' batch/*.yaml`. Never make a second work for something that is on the list.
- **Do as they did.** Name works, divide them into parts and spell people the way that they are there, so that one composer's works all look alike.
- **Your numbers go on from theirs.** The task says where yours start.
- **An album can go on from their last page to your first.** Then write only the rest of its [tracks](#3-you-write-your-pages), under the same number.
- **If something there is wrong, put it right,** in their file. Only do that if you have looked it up. A person sees what you changed.
- **Write `notes.md` for the next agent** when you are done, if the task says that there is one: at most 2 KB. The one before you may have left one: keep what still matters, and replace the rest.
  Say what the lists don't: how you divided or named something and why, what is odd about an album that goes on, what turned out to be a trap. No list of what you did.

The first agent of a chain sets the example for all the others.

### 2. You get a folder

Everything is in it. There is no web to search.

| | |
|---|---|
| `songs/01.txt`, ... | The songs to describe, by album, in pages. |
| `batch/` | Where your pages go. |
| `notes.md` | In a chain: what the agent before you wants you to know, and then what you want the next one to. |
| `./check` | Reads all your pages so far, and says what is wrong. It changes nothing, so run it as often as you like. `./check --show` also prints each song next to what you say it plays. `./check --partial` doesn't mind the songs that you haven't got to yet. |
| `./sql` | Asks a copy of [MusicBrainz](#asking-musicbrainz) something, in SQL. |

A page of songs looks like this:

```
ALBUM Soul Station
      mb  releases called Soul Station by Hank Mobley: mb 1462769 (1960, 6 tracks), mb 8274 (1987, 6 tracks)
  album credit, artist: Hank Mobley
  file tag year: 1960
  S1  Remember  (5:41)  [composer: Irving Berlin]
      mb  work, mb 12468028: Remember: composer: Irving Berlin (1925); librettist: Irving Berlin (1925); 127 recordings
      mb  recordings of it by Hank Mobley are from 1960
  (track 2 of the album isn't in the library)
  S2  Dig Dis  (6:08)
      mb  work, mb 13823998: Dig Dis: writer: Hank Mobley; earliest release 1960; 3 recordings
```

- What the file says of every song on the album is under its name. What it says of one song is in `[brackets]`.
- Songs are in the order of the album, by disc and by track.
- A line with *versions and editions of it* means that you have to choose. What is played decides: which parts it has, who completed or arranged it, and what the notes of the album or the performers' other recordings say.
- Lines that start with `mb` are what MusicBrainz has. A script found these by title and name, so now and then one is a different piece with
  the same title, or another edition.
- A year in brackets after the writers of a work is when they wrote it, and one after a release is when it came out.
- A line may say that the library has other songs of the album that are not yours to describe. They aren't missing.

### 3. You write your pages

Take one page at a time. For each piece on it, ask: what is this, who wrote it, who wrote its words, when, and who is playing? Look up what the page doesn't confirm. Then write the
descriptions of `songs/01.txt` to `batch/01.yaml`, and so on. A page has these at the top, and nothing else. Leave out what you don't need:

| | |
|---|---|
| `about` | One line on what the page is about, for whoever reviews it. |
| `groups` | Which of the names on the page are groups, such as orchestras and bands. |
| `shared` | What you want to write [only once](#saying-something-once). |
| `works` | `W1`, `W2`, ... |
| `recordings` | `R1`, `R2`, ... |
| `skipped` | Songs that aren't worth having, with the reason: `skipped: {S9: Four seconds of silence.}` That also goes for a second copy of a track. |

Every song is on one track, or in `skipped`.

**Numbers go on from one page to the next.** If page 2 has another recording of a work from page 1, its tracks play `W7` again, with no need to describe `W7` twice.
You can go back and change an earlier page. If an album goes on over two pages, the second has only the rest of its tracks: `R3: {tracks: {S31: W9.4}}`, or
`R3: {tracks: {R3.2: {tracks: {S31: W9.4}}}}` in a part. A work can't go on like that: add its other parts where it is described.

**Mind the YAML.** Quote a name with a colon, a comma or `#` in it: `W7.4: "Chorus: First words"`. Inside `{ }`, quote a note with a comma in it, or YAML takes it for two.
Write the files so that an apostrophe stays one: a shell can garble it.

### 4. You check them

Run `./check`, and put right what it finds. It says three kinds of things:

- **error**: a mistake in the form, or something left out that is always asked. All of these have to go.
- **warning**: something odd, such as a recording from before the work was written. Look at each. If you were right, leave it.
- **open**: the questions that you answered with `unknown`, by field, and what they are about. Look once more. What no source tells stays `unknown`.

It rehearses the import, on a copy of the database that it throws away. So whatever passes it can be imported.

**You are finished when every song on every page has its place, `./check` has no errors, and you have looked at the rest of what it says.**

### 5. The batches are merged

A script puts all the batches together, so that everything is there once:

- **People and groups** are one if they have the same name, or if MusicBrainz knows both names as one artist.
- **Works** are one if they have the same `mb`. Otherwise they need the same name, composer and arranger, and opus and catalog numbers that don't differ. Songs
  are also compared by title, without what only names a version, and by writers and performers. Works with two different `mb` are never one.
- **Parts of works** are matched by name, and then by place. So another batch can have all the movements where yours has two.
- **Albums** are one if they have the same `mb`. Their tracks are put together.
- **If two batches disagree**, the work with the most parts is kept, what it doesn't know is filled in from the other, a source counts more than an *AI suggestion*, and a person is told of the rest.

So a right `mb`, the usual name of a piece and full names of people are worth your care: they are how *Tosca* in your batch meets *Tosca* in another.

### 6. A person reviews it, and it is imported

The importer works out what follows from the rest: how names sort, which tags are new, who somebody is in MusicBrainz, how long a track is, and what to call a recording that has no name.
You needn't write any of that.

## External Data

### Only what you have confirmed

**You may not use anything that you only remember.** You know a great deal about music, and most of it is right, but nobody can tell which part isn't. A year, a name, a line-up, a movement's title or an opus number that sounds right and has no
source is worse than a gap: the gap can be filled later, and the mistake will be believed.

These are sources:

1. **MusicBrainz**, by `./sql` or on the `mb` lines of a page.
2. **What the file says**: its title, artist, composer, year and comments. It is what somebody typed, so where MusicBrainz says otherwise about the same thing, MusicBrainz counts.
3. **This guide**, such as for which period a composer belongs to.
4. Another authoritative source, but only if it was given to you in your folder.

So what you know is for **finding**, and a source is for **confirming**. If you recognize a garbled title, or remember that a song is from a musical, or who the drummer must be, look that up. If the source agrees, write it.
If it doesn't say, the answer is `unknown`, or you leave the field out. Don't write down what you suspect in a note either. The one exception is [`composed`](#composed).

**What you may judge for yourself** is how to sort what is confirmed: its `type`, `genre` and `period`, whether it is a *Standard*, who plays out in front, what makes a part, and whether an album is real.

MusicBrainz is written by volunteers, and has mistakes and gaps. If two entries disagree, or one can't be true, such as a recording from before the composer was born, look for a second entry that settles it.

### Asking MusicBrainz

`./sql` runs queries on a copy of MusicBrainz, in DuckDB, which you can only read. It has two million works and their authors, and who played on which recording. It is strong on who wrote
the music and the words, on the parts of classical works, and on casts. It often doesn't say when a work was composed, or who plays on an old jazz record.

```sh
./sql <<'END'
-- Who wrote it, and when did anybody first release it?
SELECT mb, title, comment, composers, composed, librettists, first_release, recordings FROM amusic.works_v
WHERE find LIKE '%cry me a river%' ORDER BY recordings DESC LIMIT 5;

-- The whole work, and not its parts
SELECT mb, title, kind, comment, composers, composed, librettists, others FROM amusic.works_v
WHERE find LIKE '%tosca%' AND find_people LIKE '%puccini%' AND part_of IS NULL ORDER BY recordings DESC LIMIT 5;

-- What has somebody made out of somebody else's work?
SELECT mb, title, relation, original, original_composers FROM amusic.work_links_v
WHERE find_people LIKE '%pabst%' AND find_original LIKE '%onegin%' LIMIT 10;

-- The parts of a work, by its mb, in order
SELECT place, title FROM amusic.work_parts_v WHERE whole_mb = 12693833 ORDER BY place LIMIT 60;

-- The editions of an album, then the tracks of one, and who plays on each
SELECT mb, title, artist, year, tracks, recorded, performers FROM amusic.releases_v
WHERE find LIKE '%soul station%' AND artist ILIKE '%mobley%' ORDER BY year LIMIT 10;
SELECT disc, position, title, recorded, performers FROM amusic.release_tracks_v WHERE release_mb = 1462769 ORDER BY disc, position LIMIT 40;

-- When somebody recorded something
SELECT title, artist, recorded, performers, first_release FROM amusic.recordings_v
WHERE find LIKE '%vissi d arte%' AND performers ILIKE '%callas%' ORDER BY recorded LIMIT 10;
END
```

**Put all the queries that you can think of in one call**, for a whole page or more. Each call makes you read everything so far again, and costs far more than one more query does. Ask only for the columns that you need,
and give every query a `LIMIT`: an answer is cut off after 600 lines.

These views are made for you:

| View | A row is | Columns |
|---|---|---|
| `amusic.works_v` | a work, or a part of one | `mb`, `title`, `comment` (which version it is), `kind`, `key`, `composers`, `composed`, `librettists` (of the words of a song, too), `others` (arrangers, revisers and whoever else wrote it, with the year), `part_of`, `first_release` (of any recording of it), `recordings` (how many), `find`, `find_people` |
| `amusic.work_parts_v` | a part in a work, however deep | `whole_mb`, `whole`, `place` (`[2, 1]` is the first part of the second part), `depth`, `mb`, `title`, `key` |
| `amusic.work_links_v` | a work made out of another one | `mb`, `title`, `comment`, `relation`, `original_mb`, `original`, `original_comment`, `original_composers`, `find`, `find_people`, `find_original`. It reads as a sentence: `title` `relation` `original`. |
| `amusic.releases_v` | an edition of an album | `mb`, `title`, `artist`, `year`, `comment`, `tracks` (how many), `recorded`, `performers`, `find` |
| `amusic.release_tracks_v` | a track of one | `release_mb`, `disc`, `position`, `title`, `seconds`, `recorded`, `performers`, `works`, `recording` |
| `amusic.recordings_v` | a recording, on whichever albums | `recording`, `title`, `artist`, `comment`, `seconds`, `first_release`, `recorded`, `performers`, `works`, `find` |

- **Search by `find`.** It has the titles in every language that MusicBrainz knows, and `find_people` has all the names of everybody who wrote the work. Both are in small letters, without accents, and with a space for all punctuation:
  *Vissi d'arte* is `vissi d arte`, and *Fauré* is `faure`. Use `LIKE '%...%'`. In other columns, use `ILIKE`, and write a quote twice: `'%d''arte%'`.
- **If nothing is found, ask for less.** Search for one telling word of the title along with the person, instead of the whole title, which may be garbled, translated, or in another order: `find LIKE '%horizon%' AND find_people LIKE '%faure%'`.
  A title may also be only the first words that are sung, or be filed under the opera or cycle that it is from. Several such queries in one call find most things.
- **If there are several**, `comment`, `others` and `work_links_v` say how versions of a work differ. Compare them with what the page says is played, before you choose.
- A line on a page that starts with `mb` has the likeliest entry for a title. It was found by a script, so it may be another piece of the same name.

The views are made from these tables, which you can join to them by those numbers:

| Table | Columns |
|---|---|
| `work`, `work_alias` | `id` (the same as `mb`), `name`, `kind`, `key`, `comment`; `work_id`, `name` |
| `work_credit` | `work_id`, `role`, `artist_id`, `artist`, `begin_year`, `end_year` |
| `work_link` | `work_id`, `relation`, `other_id`, `position`. `other_id` is the part, or what was made out of `work_id`. |
| `artist`, `artist_alias` | `id`, `name`, `sort_name`, `kind` (*Person*, *Group*, ...), `begin_year`, `end_year`, `comment`; `artist_id`, `name` |
| `recording`, `recording_work` | `id`, `name`, `artist`, `first_released`; `recording_id`, `work_id`, `detail` (*live*, *cover*, ...) |
| `recording_credit`, `release_credit` | `recording_id` or `release_id`, `role`, `detail` (which voice or instrument), `artist_id`, `artist`, `begin_year`, `end_year` |
| `release`, `track` | `id`, `name`, `artist`, `year`; `release_id`, `disc`, `position`, `name`, `recording_id` |

### The ID attributes

An ID ties a thing to its entry in MusicBrainz. The app links to it, and [the merge](#5-the-batches-are-merged) goes by it before anything else, so a wrong one does more harm than none.

You only write `mb`, on works and records. It is the number in the column `mb` of `works_v` or `releases_v`, or after `mb` on a page: `mb: 12575323`.
The importer turns it into the lasting ID, and adds those that you don't write:

| In the app | On | Comes from |
|---|---|---|
| `eid_mb_work` | a work, or a part of one | your `mb` |
| `eid_mb_release` | a record | your `mb` |
| `eid_mb_recording` | a track | the file, if it has one |
| `eid_mb_artist` | a person or group | the credits of the entries that you give |

- It has to be an entry of the right sort: from `works_v` for a work, and from `releases_v` for a record. The number of a `recording` goes nowhere.
- `none` if you have looked, and there isn't an entry. Never take the number of something close, such as an arrangement for the original.
- `./check` warns if the entry has another name, or is by somebody else. Look again, though a name in another language is fine.

## Examples

### A whole page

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
  S4  Cry Me A River (Live)  (4:36)  [artist: Ella Fitzgerald; year: 1962]
  S5  Cry Me A River  (2:54)  [artist: Julie London; year: 2003]
```

are described like this:

```yaml
about: Tosca highlights with Callas, and two recordings of Cry Me a River.

groups: [La Scala Orchestra]

works:
  W1:
    name: Tosca
    composer: Giacomo Puccini
    librettist: [Luigi Illica, Giuseppe Giacosa]
    composed: 1900
    mb: 12575323
    type: Opera
    period: Late Romantic
    parts:
      W1.1: Act I
      W1.2: Act II
      W1.3: Act III
  W2:
    name: Cry Me a River
    composer: Arthur Hamilton
    librettist: Arthur Hamilton
    composed: 1955
    mb: 306432
    type: Song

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
    tags: [Album, Excerpt]
    tracks:
      S1: W1.1
      S2: W1.1
      S3: W1.2
  R2:
    recorded: 1962
    vocalists: Ella Fitzgerald
    performers: {Paul Smith: piano, Wilfred Middlebrooks: bass, Stan Levey: drums}
    genre: Jazz
    variant: [Standard, Live]
    tracks:
      S4: W2
  R3:
    recorded: 1955
    vocalists: Julie London
    performers: {Barney Kessel: guitar, Ray Leatherwood: bass}
    genre: Jazz
    variant: Standard
    notes:
      recorded: Originally 2003, corrected to 1955 on import
    tracks:
      S5: W2
```

Look at what the answer has that the songs don't say, and that MusicBrainz does: who wrote the words of *Tosca*, that *Vissi
d'arte* is in Act II, who wrote *Cry Me a River* and who plays on it, and that 1997 and
2003 are when discs came out. MusicBrainz knows of no album called *Jazz Favorites* with Ella Fitzgerald and Julie London on it: it is a name that somebody
made up to file things under, and the two songs have nothing to do with each other. So they are recordings by themselves. They have no `name`, `album_artist`, `released` or `mb`, which are
only for records.

### Saying something once

What is the same in many places can be written once, under `shared`, and named with `&`. These are YAML's anchors. `*name` puts it
in as a value, and `<<: *name` puts in all its fields. A field written out beside `<<` wins. A name works
within its own page.

```yaml
shared:
  rh: &rh [Richard Rodgers]
  ella: &ella {recorded: 1956, vocalists: Ella Fitzgerald, performers: Buddy Bregman Orchestra, genre: Jazz, variant: Standard}

groups: [Buddy Bregman Orchestra]

works:
  W8: {name: Mountain Greenery, composer: *rh, librettist: Lorenz Hart, composed: 1926, mb: 7960733, type: Song}
  W9: {name: Ten Cents a Dance, composer: *rh, librettist: Lorenz Hart, composed: 1930, mb: 7699712, type: Song}

recordings:
  R9: {<<: *ella, tracks: {S11: W8}}
  R10: {<<: *ella, tracks: {S12: W9}}
```

Put in it what is truly the same, such as who plays on songs that are on no album together. What differs from piece to piece,
such as when it was written, is a question to ask each time.

### The parts of a work

Parts of parts are in the same list, by number. A part is a name, or has fields if there is more to say:

```yaml
works:
  W19:
    name: Eugene Onegin
    composer: Pyotr Ilyich Tchaikovsky
    librettist: [Konstantin Shilovsky, Pyotr Ilyich Tchaikovsky]
    composed: 1878
    opus_no: 24
    mb: 12482942
    type: Opera
    period: Romantic
    parts:
      W19.1: Introduction
      W19.2: Act I
      W19.2.1: Scene 1
      W19.2.2: Scene 2
      W19.3: Act II
      W19.3.1: Scene 1
      W19.3.2: Scene 2
      W19.4: Act III
  W20:
    name: L'Horizon chimérique
    composer: Gabriel Fauré
    librettist: Jean de La Ville de Mirmont
    composed: 1921
    opus_no: 118
    mb: 12693833
    type: Song Cycle
    genre: Classical
    period: Late Romantic
    parts:
      W20.1: La mer est infinie
      W20.2: {name: Je me suis embarqué, mb: 12062625}
      W20.3: {name: "Diane, Séléné", mb: 12062626}
      W20.4: "Vaisseaux, nous vous aurons aimés"
```

The opera is cut short. Give all the parts of a work, if MusicBrainz has them, even if no song plays some. If it doesn't, give those that are played, as the songs name them.
Number them from 1 without gaps, whichever they are: parts are matched with those of other batches by their names.

- **A track plays the smallest parts there are**, `W19.2.1` and not `W19.2`. If it plays several, list them. If a disc cuts
  a movement into several tracks, that is still one part, and they all play it. So does a track with only a bit of it.
- **Name a movement as the score does**, in the original language, without its number, even if the file or the performance has it in another: by its tempo or title, as in `Andante con moto`. A number with words is what it is, and the first
  of them: `Aria: ...`. Acts, scenes and books that have only a number are called `Act I`, `Scene 1`, `Book I`.
- **An opera** has acts, and an act has scenes. Many songs can play one scene: a song is often
  named after the line that is sung first. If each act is a single scene, the acts are enough. An act that is only one thing has no parts.
- **An opera without numbered scenes** is divided where the setting changes, with a note on the opera that says so. If an act has no changes and yet many tracks, its parts are the main numbers that a listener would look for,
  each named after its first words. What lies between two of them belongs to the one before it.
- **An opera in numbers**, as most were until the middle of the 19th century, has those as the parts of an act, instead of scenes: the arias, duets and finales, as MusicBrainz or the songs name them.
- **An overture to the whole opera** is a part of its own before Act I, so Act I is then `W1.2`. So is a sung prologue. **The prelude to an act** is the first part of
  that act, before its first scene. Call it what the score does, such as `Vorspiel`.
- **A cantata, a Passion, an oratorio or a mass** has its numbers as parts: each chorus, aria and recitative, right under the work.

### One work, or several?

Ask whether the whole is a piece of music, or only a publication:

- **Songs are one work if they are a cycle**: the whole has a title of its own, and is performed as a whole. Then the songs are its parts, and the words, the date, the catalog number and the `mb` of each go on its part.
- **A song that is in no cycle is a work of its own**, even if it was published together with others under one opus number. The title of such a set only says what is in it, like *Four Songs*. Its place in the opus goes in `opus_no`, as in `59/3`.
- **Short pieces for instruments are one work if the set is known as one**: it has a title or an opus number, MusicBrainz has an entry for it with the pieces as parts, and it is mostly played whole. Variations always are. Any other short piece is a work of its own.
- **Whatever has movements itself is a work of its own**, even if it was published in a set: six quartets under one opus number are six works, with `opus_no: 1/1` to `1/6`. So are the concertos and suites of a set, and the operas of a cycle.
- **A collection has another level only if its books stand by themselves**, each finished and published as a whole. If the books only divide it up for the printer, its pieces are right under the work.
- **A song from a musical, a film or an opera is a work of its own when jazz or pop musicians play it.** On a recording of the
  opera itself, or of an aria by a classical singer, the track plays a part of the opera.

### Arrangements and completions

Has somebody else, or the composer later, made something new out of a piece? What they did decides:

- **An arrangement is a work of its own**, even by the same composer. It is one if somebody wrote the piece down for other forces than the original: a transcription, a reduction, an orchestration.
  It needs **both people**: the `composer` is whoever wrote the original, and the `arranger` whoever arranged or transcribed it. `composed` is when the arrangement was made. Put what it is for in the name, if the name is the same: *(organ)*. It has its own parts.
- **A completion is a work of its own** too, as somebody composed new music for it. It needs **both people as `composer`**: whoever began it, and whoever completed it. `composed` is when it was completed, and it is tagged *Completion*.
  An unfinished work that is played with all of its movements is a completion: find out whose.
- **A new piece on somebody's themes**, such as variations, a fantasy or a paraphrase, is by whoever wrote the new piece. The other composer isn't credited, but is often in the title.
- **It is still the same work** if the composer revised it, if it is merely played on another instrument, or if somebody orchestrated it for its first performances.

Don't go by which role MusicBrainz gives somebody. It often has only the arranger or the completer, as the composer. `amusic.work_links_v` leads to the original, and says who composed that. So does a line on a page such as `arrangement of` or `based on`.

An arrangement or a completion can be filed under the name of the original, and not under the title that the file has. So if you don't find it, look for everything that this person made out of the original: in `amusic.work_links_v`, by `find_people` and `find_original`. For a piece from an opera or a cycle, the original has the name of the opera or the cycle in it.

- **A jazz or pop performance** of a song isn't an arrangement. It plays the song.

### Albums

An album is a disc, set or record as it was sold. The songs' own album may be that, or a name somebody
made up to file things under. Which release did these songs come out on?
Its title, performers and tracks tell you. If there was such a release, it is one recording, with its tracks in order, even if we have only a few of them.
If these songs were never sold together, each work is a recording of its own, without a `name`.

How to tell? A name that is only a composer and a sort of music, like *Composer, Organ works*, is a label that somebody made up, though the songs under it may well be one
disc, or several. A name that reads like a title, with tracks that fit together, is real, even if MusicBrainz doesn't have it: then `mb` is `none`. Look for the
release among those by the same performers. If you can't find it, each work is a recording of its own. So is a single song from an album, filed under a made-up name.

A box set is one recording too, as it was sold, even if its discs have different years on them. Its discs are no parts: only what the next paragraphs say makes a part.

Most albums are by the same people throughout, and need nothing on their tracks. If the tracks differ, say so on the tracks. Remember that names add up:

```yaml
recordings:
  R11:
    name: Local Hero
    album_artist: Mark Knopfler
    released: 1983
    mb: 35505
    recorded: 1983
    soloists: {Mark Knopfler: guitar}
    performers: {Alan Clark: piano}
    tags: Album
    tracks:
      S13: W10.1
      S14: {plays: W11, vocalists: Gerry Rafferty}
      S15: W10.2
      S16: {plays: W12, soloists: {Michael Brecker: saxophone}}
```

If a run of tracks has its own performers, as when a disc has two symphonies by two orchestras, make it a **part** of the album,
numbered like the parts of a work. A part has the same fields as a recording:

```yaml
groups: [Czech Philharmonic, Brno Philharmonic]

recordings:
  R12:
    name: "César Franck: Symphony in D minor / Pierre-Octave Ferroud: Symphony in A"
    album_artist: [Czech Philharmonic, Charles Munch, Brno Philharmonic, Miloš Konvalinka]
    released: 1995
    mb: 1902953
    tags: Album
    tracks:
      R12.1:
        recorded: 1957
        conductor: Charles Munch
        performers: Czech Philharmonic
        tracks: {S17: W13.1, S18: W13.2}
      R12.2:
        recorded: 1966
        conductor: Miloš Konvalinka
        performers: Brno Philharmonic
        tracks: {S19: W14.1, S20: W14.2}
```

Two performances of one work on one album need parts to keep them apart, even by the same people, and even if each is only one track. So do two arias from one opera by two singers.
If a record is all versions of one song, each is a part. If an album has a few alternate takes at the end, its usual tracks stay as they are, and only the others go in a part. One part can hold the alternate takes of several songs, if it has no more than one of each.
That is because of [how the app finds performances](#performances). Discs, acts and works need no parts of their own if the same people play.

### A track that we don't have

It can still have its place on the album. It is numbered `M1`, `M2` and so on, through all the pages,
and stands where it belongs among the others:

```yaml
recordings:
  R13:
    name: Soul Station
    album_artist: Hank Mobley
    released: 1960
    mb: 1462769
    recorded: 1960
    soloists: {Hank Mobley: tenor saxophone}
    performers: {Wynton Kelly: piano, Paul Chambers: double bass, Art Blakey: drums}
    genre: Jazz
    tags: Album
    tracks:
      S23: {plays: W16, variant: Standard}
      M1: {name: This I Dig of You, plays: W17}
      S24: W18
```

Add one only if something shows that it exists: the release that you give as `mb` has it (`amusic.release_tracks_v` lists them all), or the page
says that a track number isn't in the library. Give its `name` only from that release. What it `plays` may be a work that is on
these pages, such as the third movement of a symphony of which we have the other three. Don't describe a new work just for a missing track. If
nothing is known but that it exists, write `M1: unknown`. This is for an album of which we have at least half. Don't list what is
missing if we have only a few of its songs, or if the release may be another edition than ours.

### Jazz

Who plays matters as much in jazz as what is played. The leader is the `soloists`, or the `vocalists` if they sing. **Everyone else who is named
is one of the `performers`**, each by name, and so is the band, if it has a name of its own. One that is only the leader's name with *Trio*, *Quartet* or *Orchestra* after it isn't.
If a source says what somebody plays, put it in their note, as in
*Soul Station* [above](#a-track-that-we-dont-have): `performers: {Wynton Kelly: piano, Art Blakey: drums}`.

If the players change from track to track, say so on the tracks, or make each session a part of the album. `amusic.release_tracks_v` says who plays on which. Look there before you
leave a line-up out: naming only the leader leaves out most of the music. If it has a line-up for some of the tracks, that is only confirmed for those.

### Pop, and whatever is like it

In pop, rock and electronic music, people listen to a record, and seldom ask who else has recorded the song. The same works and recordings
hold it:

- **Each release is a recording**: the single, the album, the deluxe edition of the album. Say which it is under `tags`:
  *Album*, *Single*, *EP* or *Compilation*.
- **Each song is a work**, of the type *Song*. It is there once, however many releases it is on. Their tracks all play it.
- **Every version of a song plays that one work**: the remix, the instrumental, the live recording and somebody else's cover.
  What sets it apart is its `variant`. If two versions are on one record, each is a [part](#albums) of it. The name of the work is the name of the song, without *(Zomboy Remix)* or *feat. Example*.
- **Whoever made a remix** is one of its `performers`. Whoever it is a remix of is too, from the record if they are on all of it.
- A single with one song is a recording with one track, like any other.

```yaml
recordings:
  R14:
    name: Lines in Wax
    album_artist: Flux Pavilion
    released: 2010
    mb: none
    recorded: 2010
    performers: Flux Pavilion
    genre: Pop
    tags: EP
    tracks:
      R14.1:
        tracks: {S21: W15}
      R14.2:
        performers: Doctor P
        variant: Remix
        tracks: {S22: W15}
```

### A piece that you can't identify

Describe it by the title that the file has, with what no source tells as `unknown`, and tag it *Needs Review*:
`W21: {name: Untitled, composer: unknown, librettist: unknown, composed: unknown, mb: none, tags: Needs Review, notes: {tags: The file has no title}}`.
