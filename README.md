# amusic

A music library built around **compositions and recordings**, not albums.

Software built for pop treats the album as the unit and the track as the atom.
Classical music has neither. The unit is the *work* (a symphony, an opera, a
song cycle); it has internal structure (movements, acts, scenes, numbers); and
the same work exists in many recordings, each worth having. iTunes has no
place for any of that, so this library's 11,921 tracks smuggle it into titles
like `Kreisleriana, Op.16 - 3. Molto agitato` and album names like
`Schumann, Piano Works`.

This repo is the first cut: a SQLite schema, a TypeScript toolchain on Bun, a
parser for the iTunes export, a hand-curated sample of 27 works and 43
recordings, and one experiment in having an agent import a second batch. Next
is an agent harness to import the whole library cheaply, then a self-hosted
Rust server with a React front end and Sonos playback.

## The model in one paragraph

A **comp** is something a composer wrote; comps form a tree, and a comp with
no parent is a **work**. A **rec** is one performance, played end to end, and
is flat. A rec is made of **spans**: ordered, half-open sample ranges of
**media** files, each span performing one comp or none at all (applause, an
intermission, the conductor talking). People and ensembles are first-class,
and the role they play lives on the **credit**, not on the person. Everything
descriptive is a **tag** from a curated vocabulary with aliases, implications,
and values. Whether a rec "is a recording of" a work is not stored; it is
derived from its spans.

## Concepts

| Term | Meaning |
|---|---|
| **node** | Every entity row is also a row in `node(id, kind)`. One id space, so tags, credits, aliases and external ids attach to anything with a real foreign key. |
| **comp** | A composition. `parent_id` + `position` make the tree. `Der Ring des Nibelungen › Die Walküre › Act III › Scene 3 › Leb wohl, du kühnes, herrliches Kind!` is five levels. |
| **work** | View: comps with no parent. |
| **rec** | One performance: same performers, same occasion, played end to end. A four-hour Walküre is one rec. A compilation album is many. Carries the tags and credits that apply to the whole performance. `rec(id, title, notes)` and nothing else. |
| **media** | One file. Usually audio; a dozen in this library are video. Sample rate, duration in samples, codec, container, iTunes persistent id, raw source record. A file may hold more than one rec. |
| **span** | `(rec_id, position, media_id, start_sample, end_sample, comp_id, title)`. The rec's playback sequence, in `position` order. `end_sample` NULL means to the end of the file. `comp_id` NULL means not a composition; then `title` says what it is. |
| **release** | An album, box or single. Provenance only: `release_item` records disc and track for each media file. |
| **person / ensemble** | Named entities with `sort_name`; `ensemble_member` links them. Schnittke is a composer on his own works and a prepared-piano player on Tabula Rasa; the role is on the credit. |
| **credit** | `(node_id, person_id | ensemble_id, role, detail, position)`. Roles are a small controlled table: composer, lyricist, librettist, poet, arranger, completer for comps; performer, soloist, singer, conductor, ensemble, leader, narrator for recs and spans; producer, label. `detail` holds instrument, voice type, or character. |
| **alias** | Alternative names for any node: translations, nicknames, iTunes spellings. |
| **external_id** | Ids in other systems, keyed by source: iTunes persistent ids today, MusicBrainz and IMSLP later. |

## Spans

The comp tree is the score's structure and is shared by every recording. A
rec's spans are one performance's structure, cut as finely as that recording
actually is. Three shapes cover everything we found:

```
Karajan / Berlin Philharmonic 1972, Verdi Requiem     19 spans over 15 files
  pos 1   media A  [0, end)          Requiem e Kyrie
  pos 2   media B  [0, end)          Dies irae › Dies irae
  …
  pos 11  media K  [0, 15.3M)        Offertorio › Domine Jesu Christe
  pos 12  media K  [15.3M, end)      Offertorio › Hostias          {boundary_estimated}
  …
  pos 16  media O  [0, 9.1M)         Libera me › Libera me
  pos 17  media O  [9.1M, 18.3M)     Libera me › Dies irae         {boundary_estimated}
  pos 18  media O  [18.3M, 27.4M)    Libera me › Requiem aeternam  {boundary_estimated}
  pos 19  media O  [27.4M, end)      Libera me › Libera me (fuga)  {boundary_estimated}

Kremer / Grindenko / Schnittke 1977, Tabula Rasa      1 span, 1 file
  pos 1   media P  [0, end)          Tabula Rasa                    ← the whole work

Dubeau / La Pietà 2009, Tabula Rasa                    2 spans, 2 files
  pos 1   media Q  [0, end)          Tabula Rasa › Ludus
  pos 2   media R  [0, end)          Tabula Rasa › Silentium

Kipling, Just So Stories (disc 1)                      13 spans, 13 files
  pos 1   media S  [0, end)          How the Whale Got His Throat
  pos 2   media T  [0, end)          How the Whale Got His Throat   ← same comp, next file
  …
```

One file holding several comps becomes several spans on one media with cut
points. One comp spread over several files becomes several spans with the same
`comp_id` on consecutive positions. Non-composed material gets a span with no
comp and a title. A cut point nobody has verified is a span tagged
`boundary_estimated`.

Offsets are in the media's own samples. Microseconds would also resolve every
sample, but the sample rate is on the media row anyway, integers are exact,
and the `span_interval` view gives seconds for the UI. Durations imported
from iTunes are millisecond estimates until a file is probed, which is why a
span that runs to the end of its file stores NULL rather than a number.

### Invariants

Enforced by triggers in `src/db/schema.sql`; each has a test in
`src/db/span.test.ts`.

1. **Contiguity.** Consecutive spans of a rec on the same media abut exactly: the previous span's `end_sample` equals this one's `start_sample`. A NULL-ended span cannot be followed by another span on the same media.
2. **No interleaving.** A rec's spans on one media occupy a consecutive run of positions. File A, file B, file A is refused.
3. **No overlap across recs.** Two recs sharing a file never claim the same samples.
4. **In bounds.** `end_sample` is at most the media's `duration_samples`.
5. **Immutable geometry.** `position`, `media_id`, `start_sample`, `end_sample` are never UPDATEd. A rec's spans are replaced wholesale in one transaction, deleting from the last position backwards and inserting first to last so the triggers always see a consistent neighbour. `AmusicDb.replaceRecSpans` does this and is the shape of the eventual `POST /rec/:id`. `splitSpan` is built on it. Only `comp_id`, `title`, `notes` change in place.
6. Deleting a span from the middle of a same-media run is refused; deleting from either end, or cascading from a rec delete, is fine. Deleting any entity row deletes its `node` row.

### Playback resolution

The `span_for_comp` view lists, for a comp, every span that plays it and how:

- `exact`: the span's comp is this comp.
- `within`: the span performs a descendant (play them all, in position order).
- `superset`: the span performs an ancestor and was never cut finer. Play it whole and tell the user. The 1977 Tabula Rasa resolves this way for "Silentium".

`rec_comp` is a **view**, not a table: the distinct (rec, comp) pairs implied
by spans, including every ancestor of each span's comp, so "recordings of
Kreisleriana" and "recordings of its third piece" are the same one-line
query. It replaces the many-to-many table we briefly considered; a span
performs exactly one comp.

Spans on one file with contiguous samples collapse into a single file play.
Seams between files are the only place gaplessness costs anything, and the
plan is to render them server-side (below).

## Tags

A curated vocabulary with aliases and implications, plus values.

- **Curated.** Tagging a node with an unknown name throws. Every tag has a `category`, used for grouping and display: form, genre, era, instrumentation, voice, attribute, performance, theme, role, meta. Around 275 tags today.
- **Aliases** redirect variant spellings to the canonical tag: `quartett` and `streichquartett` to `string_quartet`, `xmas` to `christmas`.
- **Implications** say "X also means Y" and chain. `string_quartet` implies `quartet`, `chamber_music`, `strings`, `violin`, `viola`, `cello`; `chamber_music` implies `classical`. Only asserted tags are stored; the `node_tag` view computes the closure with a recursive CTE at query time, so changing an implication retroactively fixes every node. Around 285 implications today.
- **Values.** A tag declares `value_type` none, text, integer or real and is written `name=value`: `key=E minor`, `opus=110`, `composed=1960`, `label=Decca`, `recorded=1987`. Values live in an `ANY` column so integers compare as integers.
- **Valued implications.** An implication may match on a value and set a value: `key=E minor` implies `tonic=E` and `mode=minor`. This is what makes the tag layer feel like a small property graph.
- **Inheritance.** A span's effective tags and credits are its own plus its rec's (`span_tag`, `span_credit`). Comp credits are inherited down the comp tree (`comp_credit`). Comp *tags* are not inherited down the tree: a movement in E minor inside a G major symphony must not match `key=G`. Join `comp_ancestor` when you want "movements of works tagged X".
- **Search.** `src/db/search.ts` parses tag expressions: `string_quartet mode=minor -incomplete`, `jazz cover`, `composed>=1800`, and turns them into EXISTS clauses over `node_tag`, optionally restricted to a node kind.

Implication discipline matters. Brahms's Ein deutsches Requiem is deliberately
not tagged `requiem`, because `requiem` implies `mass` and `liturgical` and
neither is true of it. Verdi's is. Britten's War Requiem is, since it sets
the Missa pro defunctis.

## Layout

```
src/itunes/plist.ts       dependency-free Apple plist parser
src/itunes/library.ts     typed Track / Playlist / Library from Library.xml
src/db/schema.sql         tables, triggers, views
src/db/db.ts              typed API over bun:sqlite; tag normalisation; replaceRecSpans, splitSpan
src/db/search.ts          tag-expression search → SQL
src/db/span.test.ts       trigger tests for the span invariants (bun test)
src/seed/vocabulary.ts    tag categories, tags, aliases, implications, credit roles
src/seed/types.ts         declarative seed format: people, ensembles, works with parts, recs with track slots
src/seed/build.ts         seed → rows; maps iTunes tracks onto the leaves of comp trees
src/seed/sample.ts        the curated 27-work sample
scripts/explore.ts        library statistics and lookups
scripts/build-db.ts       build data/amusic.sqlite from vocabulary + sample + Library.xml
scripts/query.ts          showcase queries: works, recs, spans, search, tree, person, why
scripts/dump-tracks.ts    pull raw track records for a batch, as TSV
scripts/check-import.ts   apply an import script to a scratch copy and grade it
import/batch2.sql         the agent-written second batch, plus its notes and my grade
```

Views worth knowing: `node_tag` and `node_tag_named` (effective tags with
depth and the tag that implied them), `span_tag`, `span_credit`, `work`,
`comp_ancestor`, `comp_path` (`Work › Part › Movement` strings and the root
work id), `comp_credit`, `span_interval` (effective end, lengths, seconds),
`rec_media` (files a rec uses, in order, derived), `rec_duration`,
`rec_comp`, `span_for_comp`.

## Running

Tooling is pinned in `.tool-versions` for mise: Bun 1.3.

```sh
bun install
unzip -j AJGiTunes.zip "iTunes Library.xml" -d data/
bun scripts/explore.ts "data/iTunes Library.xml"               # library summary
bun scripts/explore.ts "data/iTunes Library.xml" tracks Kreisleriana
bun scripts/build-db.ts                                         # → data/amusic.sqlite, ~300 ms
bun test                                                        # span invariants
bun scripts/query.ts                                            # every showcase section
bun scripts/query.ts data/amusic.sqlite recs "Silentium"        # exact + superset resolution
bun scripts/query.ts data/amusic.sqlite spans "Karajan / Berlin"
bun scripts/query.ts data/amusic.sqlite search comp "string_quartet mode=minor"
bun scripts/query.ts data/amusic.sqlite tree "Walküre"
bun scripts/query.ts data/amusic.sqlite why "Emperor"           # where each effective tag came from
bun scripts/query.ts data/amusic.sqlite person Schnittke
bun run typecheck
bun scripts/check-import.ts import/batch2.sql                   # grade an import against a scratch copy
```

## The sample

27 works, 43 recs, 316 spans over 310 files, 101 people, 27 ensembles, 38
releases. Chosen to exercise the design rather than to be representative:

- **Many recordings of one work.** Kreisleriana by Horowitz, Argerich and Ashkenazy. The Emperor Concerto on a modern piano (Ashkenazy/Solti) and a fortepiano (Tan/Norrington). Night and Day three times by Oscar Peterson. White Christmas by Crosby, Sinatra and Charlie Parker.
- **Deep hierarchy.** The Ring as one work containing four operas, Walküre split into acts, scenes and numbers. Mahler's Fifth with five movements in three parts. Verdi's Dies irae with nine sub-sections.
- **Recordings cut differently from the score.** Karajan's Libera me on one track, four spans with estimated boundaries. Gardiner's Messiah with Nos. 8 and 9 on one track. Tabula Rasa unsplit in 1977 and split in 2009.
- **Incomplete.** Winterreise is missing "Gute Nacht" in the library: 23 spans against a 24-song comp, tagged `incomplete missing_tracks`.
- **Excerpts and arrangements.** The Goldberg Aria on the English Patient soundtrack is a rec whose single span performs the Aria comp. The Swingle Singers' vocalese of two movements of BWV 140.
- **One person, several roles.** Wagner composer and librettist. Bernstein and Ashkenazy conductor and pianist. Schnittke composer elsewhere, prepared-piano player here. Berlin and Porter composer and lyricist. Flanders lyricist, Swann composer.
- **No composer.** Go Down, Moses is `traditional` with no composer credit.
- **Data-quality flags.** `needs_review` on Argerich's Kreisleriana (iTunes mis-titles No. 3) and Solti's Verdi (garbage artist fields on disc 2).

## What the export looks like

- 11,921 tracks, 615 albums, 233 playlists (mostly smart playlists per composer, artist and album). About 9,000 tracks are Classical or Opera, about 1,300 Jazz in three genre spellings, and the rest Soundtrack, Holiday, Rock, Cabaret, Folk, Pop, Country, Children's, Books & Spoken, and 48 voice memos.
- Bach is 1,657 tracks, 1,182 of them the Gardiner cantata pilgrimage. Then Mozart, Beethoven, Shostakovich, Haydn, Richard Strauss, Wagner, Schumann, Brahms, Walton, Schubert, Messiaen.
- Structure lives in titles. About 8,500 tracks use `Work - Movement`; about 1,200 use `Work: Movement`. The recording is often disambiguated inside the title: `Symphony No.5 (Rattle, BPO) - I. Trauermarsch`. Albums are mostly synthetic groupings like `Beethoven, Symphonies` that merge several real releases.
- iTunes' own Work and Movement fields appear on 8 tracks; Grouping on 125. Ratings are unused. Play counts exist for about half the tracks.
- Composer strings are surnames for classical (`Bach`, `Strauss, Richard`, `Elgar-Payne`), full multi-author strings for popular music (`Michael Flanders/Donald Swann`, `Kostas/Pamela Brown Hayes`), and wrong often enough to matter: `Traditional` on Silent Night, `Op.21` on Beethoven's Third, `BWV1060` on the Art of Fugue.

## Authoring guide

The contract for anyone, human or agent, adding music. The sample uses the
TypeScript seed format; bulk import will use plain SQL against
`data/amusic.sqlite` with `PRAGMA foreign_keys = ON`. Same rules either way.

**Start from the work.** Identify the composition, its structure, and every
recording of it or of its parts among the source tracks. Never start from an
album.

**Identity and reuse.** Insert the `node(id, kind)` row first, then the entity
row with the same id; SQL scripts pick explicit ids from a block they own
(the sample is below 5,000; the second batch starts at 500,000). Look people,
ensembles, releases and media up by name, alias, or `(source, source_id)`
before creating them. Full names in natural order with a surname-first
`sort_name`; iTunes spellings as aliases.

**Comps.** Canonical title in the original language; catalog, opus, key,
dates and nickname go in tags, not the title, unless the nickname is how the
work is known. Children are the score's structure, as deep as the score
warrants, never a level invented because a recording splits it that way.
Composer credits on the root; text authors as poet, librettist or lyricist;
traditional material tagged `traditional` with no composer. One form tag, an
era tag for classical, `key=`, `opus=`, `catalog=`, `composed=`, `language=`
when known, plus theme and instrumentation tags that are not already implied.
Movements carry their part-type and their own key when it differs.

**Recs.** One per performance. `title` is performers and year:
`"Rattle / Berlin Philharmonic, 2002"`. Credits with instrument, voice type or
character in `detail`. Tags: `recorded=` for the session year, `label=`,
`live` or `studio`, `hip` or `period_instruments`, `mono`, `cover`,
`arrangement`, `excerpt`, `incomplete` plus `missing_tracks` when the library
lacks parts, `reference_recording` sparingly, `needs_review` whenever you
guessed.

**Spans.** One per source track in the common case, `start_sample = 0`,
`end_sample = NULL`, `comp_id` the comp that track performs. Several comps on
one track: several spans on one media with boundaries proportional to typical
section lengths when you know them and evenly spaced when you don't, every
span after the first tagged `boundary_estimated`. One comp over several
tracks: several spans with the same comp on consecutive positions.
Non-musical material that belongs to the performance: a span with no comp, a
title, and one of `applause`, `spoken_intro`, `narration`, `intermission`,
`tuning`, `encore`. Insert in position order inside one transaction and let
the triggers check you.

**Media and releases.** One media row per file keyed by the iTunes persistent
id, with `duration_samples = round(totalTimeMs × sampleRate / 1000)`, codec
and container from the iTunes kind, the raw title and the raw record kept for
auditing. One release per album title, found or created, with disc and track
in `release_item`. The same performance on two albums is one rec; the second
file is media plus `release_item` only, and the schema does not yet make it
playable.

**Honesty.** iTunes fields are evidence. Correct them and say so in `notes`.
Omit what you don't know. Tag what you guessed. Strip performer
disambiguators from comp titles; they belong to the rec.

## Playback plan (not built)

Gaps come from three places: lossy codecs padding the start and end of every
file, the player switching URLs, and cutting a compressed stream at a frame
boundary instead of a sample. One fix covers all three: the server renders
each playback unit from spans, decoding to PCM, cutting at exact samples,
concatenating across files, and encoding to FLAC. That is about 1 Mbps for
CD audio, comfortable on a 10 Mbps link with headroom, and what even
first-generation Sonos players decode natively. Encoding runs well over a
hundred times real time at a low compression level, so a ten-minute movement
renders in a few seconds and streams from its first frame.

Renders are cached on disk, keyed by the source file's content hash, sample
range, output codec, and an encoder version, with an LRU cap and a TTL. When
a queue is built, the next few items are warmed ahead. The default Sonos
queue item is one span, so the speaker's own skip and back buttons move
between movements. If per-item gapless playback proves unreliable on real
hardware, the fallback is to render runs of spans that must be seamless (cut
from one file, or joined by an `attacca` tag) as one item and seek inside it.
A per-zone low-bandwidth switch renders AAC instead, accepting the
generation loss from AAC sources. The browser backend schedules PCM buffers
with Web Audio and is gapless by construction. The first hardware test is a
sine WAV cut into three spans, recorded from a speaker's line out.

## The import experiment

To see whether the authoring guide is enough for an agent, I pulled 160
tracks in 20 groups from the export (deliberately including noise: a
mislabelled Swingle fugue, "I'm in the Mood for Love" next to "In the Mood",
the same performance on two albums three times, stories split across files,
a country album with multi-author composer strings) and handed them to a
fresh agent with this document, the schema, the vocabulary and the sample.

It wrote 3,070 lines of SQL in 20 minutes and 231k tokens: 31 works, 149
comps, 45 recs, 152 spans, 148 media, 26 releases, 58 people, 16 ensembles, 4
new tags and 1 new role, applying cleanly with every trigger satisfied. It
reused the 18 people and 7 ensembles that already existed. Its judgement was
at or above the hand-curated sample: it corrected my brief on the Enigma
Variations, remapped the Rite of Spring's sections onto mistitled tracks by
duration, fixed BWV 1060 to BWV 1080, refused to credit choirs in a cantata
with no chorus, and flagged every fact it supplied from knowledge with
`needs_review`. Its mistakes were an era tag or two and a voice type.

What that says about the harness: judgement is not the bottleneck, output
format is. Most of the cost was emitting SQL at twenty lines per track; the
declarative seed format is closer to one line per track. Agents should emit
seed specs and let the builder make rows. The README-as-contract worked with
triggers as the safety net. Noise is handled well when the agent is told it
exists. The notes file it wrote was the most useful artefact for grading, and
`scripts/check-import.ts` catches structure but not judgement.

## Open questions

- **Alternative media for a span.** The same performance on two releases came up three times in twenty works. A second media row per span, or a `media_variant` table, is needed before bulk import or many files stay unreachable from playback.
- **Studio albums.** Is a pop studio album one rec with twelve spans (one session by the guide's definition) or twelve recs? The sample says twelve; the guide should decide.
- **Era tags** are chronological and stylistic at once. Debussy in 1890 and Allegri in 1638 both needed a note. Either add stylistic tags or state that era means date.
- **Materialised effective tags.** The recursive view is fine at this size; the Rust server may want a triggered `effective_tag` table for indexed search.
- **Cut points.** Estimated boundaries should be replaced by silence detection at import and a mark-while-listening tool in the UI.
- **Comp identity across the import.** Matching twenty spellings of "Symphony No.5 in C minor, Op.67" to one comp is the harness's job; `alias` and `external_id` are its hooks.
