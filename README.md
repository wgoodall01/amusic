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

There are **things**: pieces of music (comps), which can have parts; recordings
(recs); people and groups; tags; and, behind the scenes, spans and media files.
Every thing has a prefixed id (`cmp_…`, `rec_…`, `psn_…`), a name, and an
optional description. People, groups and tags also have **handles**, short
lower_snake_case names that are unique across every kind of thing, so `mahler`
and `concerto` can't collide; other things usually don't need one.
Things are connected by **links**, directed typed edges with a free-text label,
read "on <type> to": this piece *composed_by* this person, this recording
*conducted_by* that one, this recording *sung_by* Nilsson "Brünnhilde, soprano". Things carry **tags**,
which are boolean and curated, with aliases and implications. Things carry
**properties**, `key=value` facts like `key=E minor` or `recorded=1987`. A
recording is made of **spans**, ordered ranges of media files measured in
samples (one sample is one PCM value, 44,100 of them a second on a CD), each
performing one comp or none at all (applause, an intermission). One rule drives
search: a thing knows about itself, the work it belongs to, the recording it is
part of, and the music it performs. So `wagner solti` finds recordings of Wagner
conducted by Solti.

## Concepts

| Term | Meaning |
|---|---|
| **thing** | Each kind has its own table: `comp`, `rec`, `span`, `media`, `person`, `grp` (because `group` is a SQL keyword), `tag`. There is no shared node table; `node_v` unions them (id, kind, name, description) for lookup and for application-level cascades. Every thing has a `name` (nullable only on spans) and an optional `description`. Ids are `<3-letter prefix>_<12 random chars>`: `cmp_`, `rec_`, `spn_`, `med_`, `psn_`, `grp_`, `tag_`; links use `lnk_`. Primary keys check their prefix; the polymorphic columns (`link.on_id`, `link.to_id`, `tagging.node_id`, `property.node_id`, `handle.id`) are plain text with no foreign key. |
| **handle** | `handle(handle, id)`, handle is the primary key. Handles are `[a-z0-9_]` only; the API normalises ("Strauss, Richard" becomes `strauss_richard`). People, groups and tags have one (`mahler`, `solti`, `vpo`, `symphony`); works, recs, spans and media usually don't, though nothing stops you (`kaiserquartett`). A thing may have several handles; the extra ones are its aliases, and the first one written is the one shown. |
| **comp** | A piece of music, or any authored, performable text (the Kipling stories are comps). `parent_id` + `sort_order` make the tree: a child must have a `sort_order`, unique among its siblings. A comp with no parent is a **work**. "Part", "movement", "number", "act" are all just children; this document uses "part" generically. |
| **rec** | One performance, played end to end: same performers, same occasion. Flat. Nothing beyond a name and description; its structure is its spans, its people are links, its facts are properties. |
| **span** | `(rec_id, sort_order, media_id, start_sample, end_sample, comp_id, name)`. The rec's playback sequence. `end_sample` NULL means to the end of the file. `comp_id` NULL means not a composition and then `name` is required (`Applause`); otherwise `name` is usually NULL and the comp's name serves. |
| **media** | One file. `name` (the track title as imported), `kind` audio or video, `location`, `sample_rate`, `duration_samples` (an estimate until probed), codec, container, bit rate, size, and slots for encoder delay and a content hash for the playback layer. No external keys: the iTunes persistent id, album, disc, track and year are properties on the file. A file may hold more than one rec. |
| **person / group** | People, and orchestras, choirs, quartets, bands, duos. Just a name and a sort name each; the role they play lives on the link. |
| **link** | `(type, on_id, to_id, label, sort_order)`, read "on_id <type> to_id", so `rec conducted_by person`, `person member_of group`, `comp dedicated_to person`, `media same_performance_as media`. A thing can't link to itself; the same type, ends and label can't be stored twice. `sort_order` is billing order. Which kinds may sit at each end is application knowledge (`LINK_TYPES` in the vocabulary), not a database rule. |
| **tag** | A thing of kind `tag`. Its `name` is what the UI shows ("string quartet"); its handle is what you type (`string_quartet`). `category` groups tags for display. Tagging is boolean: `tagging(node_id, tag_id)`; `tag_implication(tag_id, implied_tag_id)` gives the hierarchy. |
| **property** | `(node_id, key, value)`, strings, keys `[a-z0-9_]`. Several values per key are allowed; an identical repeat is refused. Which keys are numeric is application knowledge (`PROPERTY_DEFS`), used by search for comparisons. |

**Ordering.** Every `sort_order` column (comp children, a rec's spans, a
thing's links) is a fractional-indexing string: keys like `a0`, `a1`, `a0V`
that sort lexicographically and can always be generated between two
neighbours, so inserting a movement or a cut point never renumbers anything.
`AmusicDb.sortKeys(n)` makes a fresh run of n keys.

**Deletes.** Foreign keys RESTRICT where they exist (a span's rec, media and
comp; a comp's parent; a tagging's or implication's tag). Nothing cascades in
the database; `AmusicDb.deleteNode` removes a thing together with its handles,
links, taggings and properties, a rec's spans, and a comp's children, and the
application asks first.

## Spans

The comp tree is the score's structure and is shared by every recording. A
rec's spans are one performance's structure, cut as finely as that recording
actually is. Three shapes cover everything we found:

```
rec "Karajan / Berlin Philharmonic, 1972"  (Verdi, Messa da Requiem)      19 spans over 15 files
   1.  media A  [0, end)          → Requiem e Kyrie
   2.  media B  [0, end)          → Dies irae › Dies irae            (the section, then a movement inside it)
   …
  11.  media K  [0, 15.3M)        → Offertorio › Domine Jesu Christe
  12.  media K  [15.3M, end)      → Offertorio › Hostias             {boundary_estimated}
   …
  16.  media O  [0, 9.1M)         → Libera me › Libera me
  17.  media O  [9.1M, 18.3M)     → Libera me › Dies irae            {boundary_estimated}
  18.  media O  [18.3M, 27.4M)    → Libera me › Requiem aeternam     {boundary_estimated}
  19.  media O  [27.4M, end)      → Libera me › Libera me (fuga)     {boundary_estimated}

rec "Kremer / Grindenko / Schnittke / Lithuanian CO / Sondeckis, 1977"  (Pärt, Tabula Rasa)   1 span
   1.  media P  [0, end)          → Tabula Rasa                       ← the whole work on one file

rec "Dubeau / La Pietà, 2009"  (Pärt, Tabula Rasa)                                              2 spans
   1.  media Q  [0, end)          → Tabula Rasa › Ludus
   2.  media R  [0, end)          → Tabula Rasa › Silentium

rec "Just So Stories, audiobook, disc 1"  (Kipling)                                             13 spans
   1.  media S  [0, end)          → How the Whale Got His Throat
   2.  media T  [0, end)          → How the Whale Got His Throat      ← same comp, next file

rec "some live concert"
   1.  media U  [0, end)          → (no comp) name "Conductor's remarks"   {spoken_intro}
   2.  media U  …
```

The numbers on the left are display order; in the table each span carries a
`sort_order` string. `[0, 15.3M)` means from sample 0 up to but not including
sample 15,300,000, about 5.8 minutes at 44.1 kHz. The right-hand column shows
the comp each span performs, as `Work › part › part`; the span's own `name` is
NULL for those and required only for the comp-less span.

One file holding several comps becomes several spans on one media with cut
points. One comp spread over several files becomes several spans with the same
`comp_id` next to each other. Non-composed material gets a span with no comp
and a name. A cut point nobody has verified is a span tagged
`boundary_estimated`.

Offsets are in the media's own samples. Microseconds would also resolve every
sample, but the sample rate is on the media row anyway, integers are exact,
and the `span_interval` query gives seconds for the UI. Durations imported
from iTunes are millisecond estimates until a file is probed, which is why a
span that runs to the end of its file stores NULL rather than a number. The
in-bounds check runs when a span is written, and only if the file has a known
duration; re-probing a file later does not re-check existing spans.

### Invariants

Enforced by triggers in `schema.sql`; each has a test in
`src/db/span.test.ts`.

1. **Contiguity.** Neighbouring spans of a rec (in `sort_order`) on the same media abut exactly: the previous span's `end_sample` equals this one's `start_sample`. A NULL-ended span cannot be followed by another span on the same media.
2. **No interleaving.** A rec's spans on one media sit next to each other in `sort_order`. File A, file B, file A is refused.
3. **No overlap across recs.** Two recs sharing a file never claim the same samples.
4. **In bounds.** `end_sample` is at most the media's `duration_samples`, when that is known. Also `start_sample ≥ 0`, `end_sample > start_sample`, and `(rec_id, sort_order)` is unique.
5. **Immutable geometry.** `rec_id`, `sort_order`, `media_id`, `start_sample`, `end_sample` are never UPDATEd. A rec's spans are replaced wholesale in one transaction: `AmusicDb.replaceRecSpans` deletes the old spans from the end backwards and inserts the new ones first to last, so the triggers always see a consistent neighbour. That call is also the shape of the eventual `POST /rec/:id`; `splitSpan` is built on it. Only `comp_id`, `name`, `description` change in place.
6. Deleting a span from the middle of a same-media run is refused; deleting from either end is fine.

### Playback resolution

The `span_for_comp` query lists, for a comp, every span that plays it and how:

- `exact`: the span's comp is this comp.
- `within`: the span performs a descendant (play them all, in `sort_order`).
- `superset`: the span performs an ancestor and was never cut finer. Play it whole and tell the user. The 1977 Tabula Rasa resolves this way for "Silentium".

`rec_comp` is derived, not stored: the distinct rec/comp pairs implied by spans,
including every ancestor of each span's comp, so "recordings of Kreisleriana"
and "recordings of its third piece" are the same one-line query. A span
performs at most one comp; there is no many-to-many table.

Spans on one file with contiguous samples collapse into a single file play.
Seams between files are the only place gaplessness costs anything, and the
plan is to render them server-side (below).

## Links

A link is a directed, typed edge with an optional free-text label, stored as
`on_id`, `type`, `to_id` and read in that order: the rec is `conducted_by`
Solti; Peterson is `member_of` the trio; the Swingle rec is `arrangement_of`
the cantata; the second file is `same_performance_as` the first. Credits are
links: the Solti Walküre rec has eight, `conducted_by` Solti, `performed_by`
the Vienna Philharmonic, and six `sung_by` links whose labels read
"Brünnhilde (soprano)". Kremer is `soloist` on the 1977 Tabula Rasa with label
"violin"; Schnittke is `performed_by` with label "prepared piano". Labels are
free text; the convention is instrument, or voice type, or "character
(voice type)". `sort_order` on a link is billing order among a thing's links
of one type.

Each link type says which kinds may sit at either end (a comp can be
`composed_by` a person or a group but never a media file); today that lives in
`LINK_TYPES` in the vocabulary and is checked by the builder, not the database.
Types today: `composed_by`, `words_by`, `arranged_by`, `completed_by`,
`dedicated_to`, `arrangement_of`, `performed_by`, `soloist`, `sung_by`,
`conducted_by`, `led_by`, `narrated_by`, `member_of`, `same_performance_as`.
Each has an inverse reading for display ("composed", "sang", "has member").

Labels are deliberately not searchable, though they are part of a link's
identity: the same type, ends and label can only be stored once. If you want
to find recordings with a fortepiano, tag the recording `fortepiano`; that is
what tags are for. Links carry no tags or properties of their own, and a thing
cannot link to itself.

## Tags

Boolean, curated, with aliases and implications.

- **Curated.** A tag is a thing of kind `tag` with a handle in the shared namespace, so tagging with an unknown handle fails to resolve. Its `name` is for display ("string quartet"); the handle (`string_quartet`) is what you type and what the seed files use. Every tag has a `category` for grouping and display: form, genre, era, instrumentation, voice, performance, theme, role, meta. About 245 tags today.
- **Aliases** are extra handles on the tag: `quartett` and `streichquartett` resolve to `string_quartet`, `xmas` to `christmas`.
- **Implications** say "X also means Y" and chain: `string_quartet` implies `quartet`, `chamber_music`, `strings`, `violin`, `viola`, `cello`; `chamber_music` implies `classical`. Only asserted tags are stored; the `tag_closure` and `node_tag` queries compute the rest with recursive CTEs, so changing an implication retroactively fixes every thing. About 230 implications today.
- **Inheritance** follows the search rule: a movement carries its work's tags, a span carries its rec's and its comp's, a rec carries its spans' comps'. `node_tag` carries `inherited` and `via_id` so each effective tag can say whether it was inherited and which asserted tag implied it.

Implication discipline matters. Brahms's Ein deutsches Requiem is deliberately
not tagged `requiem`, because `requiem` implies `mass` and `liturgical` and
neither is true of it. Verdi's is.

## Properties

Facts with values: `key=E minor`, `opus=110`, `catalog=BWV 988`,
`composed=1741`, `recorded=1987`, `label=Decca`, `language=German`,
`character=Wotan`. Stored as strings in `property(node_id, key, value)`; the
vocabulary's `PROPERTY_DEFS` says which keys are numeric, so `composed>=1800`
compares as a number. A thing may hold several values for one key (War
Requiem: `language=Latin` and `language=English`). Nothing is derived from a
value: `key=E minor` is just that string; there is no `tonic` or `mode`.

Inheritance is "own value wins, otherwise inherited": a movement in E minor
inside a G major symphony matches `key=E minor` and not `key=G major`; a
movement with no key of its own matches its work's. The `node_property` query
does this.

## Search

`src/db/search.ts`. Terms are handles, properties, or negations:

```
mahler                      anything linked to Mahler, or that is / is part of / performs something linked to him
concerto                    anything tagged concerto, implications included
wagner solti                recordings of Wagner conducted by Solti
key="E minor" -incomplete   property match (quote multi-word values), negation
composed>=1800 symphony     numeric comparison on a key the vocabulary marks numeric
```

A term is resolved by id, then handle (aliases are handles too; "Mahler" is
normalised to `mahler`). If it names a tag, the result must carry that tag;
otherwise the result must be linked to that thing in either direction, or be
it, or know about it. Works have no handle by default, so you reach
one through its composer and tags (`bach variations`) or through the UI. Results default to comps, recs, people and groups;
pass a kind to search spans, media or tags.

## Layout

```
src/itunes/plist.ts       dependency-free Apple plist parser
src/itunes/library.ts     typed Track / Playlist / Library from Library.xml
schema.sql                tables, triggers, and the one view (node_v)
src/db/queries.ts         derived queries as CTEs: knows_about, node_tag, comp_path, span_for_comp…
src/db/db.ts              typed API over bun:sqlite; tag normalisation; replaceRecSpans, splitSpan
src/db/search.ts          search terms → SQL over the knows_about rule
src/db/span.test.ts       tests: ids and handles, links, span invariants, search (bun test)
src/seed/vocabulary.ts    tag categories, tags, aliases, implications; link types; property keys
src/seed/types.ts         declarative seed format: people, groups, works with parts, recs with track slots
src/seed/build.ts         seed → rows; credits become links, tokens become tags or properties
src/seed/sample.ts        the curated 27-work sample
scripts/explore.ts        library statistics and lookups
scripts/build-db.ts       build data/amusic.sqlite from vocabulary + sample + Library.xml
scripts/query.ts          showcase queries: works, recs, spans, search, tree, thing, why
scripts/dump-tracks.ts    pull raw track records for a batch, as TSV
scripts/check-import.ts   apply an import script to a scratch copy and grade it
import/batch2.sql         the agent-written second batch, plus its notes and my grade
```

The schema has one view, `node_v`. Everything derived is a CTE in
`src/db/queries.ts`, prepended to queries with `withPrelude()`: `knows_about`
(the search rule), `tag_closure`, `node_tag` (effective tags, inherited or
implied, and by what), `node_property`, `node_link`, `comp_ancestor`,
`comp_path` (`Work › Part › Movement` strings and the root work id),
`span_interval` (effective end, lengths, seconds), `rec_duration`,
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
bun scripts/query.ts data/amusic.sqlite search "wagner solti"
bun scripts/query.ts data/amusic.sqlite search comp 'string_quartet key="C minor"'
bun scripts/query.ts data/amusic.sqlite tree "Symphony No. 5"
bun scripts/query.ts data/amusic.sqlite why Emperor                  # where each tag/property came from
bun scripts/query.ts data/amusic.sqlite thing schnittke         # a thing and all its links
bun run typecheck
bun scripts/check-import.ts some-import.sql [baseline.sqlite] [tracks.tsv]   # grade an import on a scratch copy
```

## The sample

27 works, 43 recs, 316 spans over 310 files, 101 people, 27 groups, 180
links, 452 handles. Chosen to exercise the design rather than to be representative:

- **Many recordings of one work.** Kreisleriana by Horowitz, Argerich and Ashkenazy. The Emperor Concerto on a modern piano (Ashkenazy/Solti) and a fortepiano (Tan/Norrington). Night and Day three times by Oscar Peterson. White Christmas by Crosby, Sinatra and Charlie Parker.
- **Deep hierarchy.** The Ring as one work containing four operas, Walküre split into acts, scenes and numbers. Mahler's Fifth with five movements in three parts. Verdi's Dies irae with nine sub-sections.
- **Recordings cut differently from the score.** Karajan's Libera me on one track, four spans with estimated boundaries. Gardiner's Messiah with Nos. 8 and 9 on one track. Tabula Rasa unsplit in 1977 and split in 2009.
- **Incomplete.** Winterreise is missing "Gute Nacht" in the library: 23 spans against a 24-song comp, tagged `incomplete missing_tracks`.
- **Excerpts and arrangements.** The Goldberg Aria on the English Patient soundtrack is a rec whose single span performs the Aria comp. The Swingle Singers' vocalese (jazz voices singing an instrumental piece) of two movements of BWV 140.
- **One person, several roles.** Wagner `composed_by` and `words_by` on the Ring. Bernstein and Ashkenazy conducting and playing. Schnittke composer elsewhere, `performed_by` "prepared piano" here. Flanders `words_by`, Swann `composed_by`.
- **No composer.** Go Down, Moses is `traditional` with no `composed_by` link.
- **Data-quality flags.** `needs_review` on Argerich's Kreisleriana (iTunes mis-titles No. 3) and Solti's Verdi (garbage artist fields on disc 2).

## What the export looks like

- 11,921 tracks, 615 albums, 233 playlists (mostly smart playlists per composer, artist and album). About 9,000 tracks are Classical or Opera, about 1,300 Jazz in three genre spellings, and the rest Soundtrack, Holiday, Rock, Cabaret, Folk, Pop, Country, Children's, Books & Spoken, and 48 voice memos.
- Bach is 1,657 tracks, 1,182 of them the Gardiner cantata pilgrimage. Then Mozart, Beethoven, Shostakovich, Haydn, Richard Strauss, Wagner, Schumann, Brahms, Walton, Schubert, Messiaen.
- Structure lives in titles. About 8,500 tracks use `Work - Movement`; about 1,200 use `Work: Movement`. The recording is often disambiguated inside the title: `Symphony No.5 (Rattle, BPO) - I. Trauermarsch`. Albums are mostly synthetic groupings like `Beethoven, Symphonies` that merge several real releases.
- iTunes' own Work and Movement fields appear on 8 tracks; Grouping on 125. Ratings are unused. Play counts exist for about half the tracks.
- Composer strings are surnames for classical (`Bach`, `Strauss, Richard`, `Elgar-Payne`), full multi-author strings for popular music (`Michael Flanders/Donald Swann`, `Kostas/Pamela Brown Hayes`), and wrong often enough to matter: `Traditional` on Silent Night, `Op.21` on Beethoven's Third, `BWV1060` on the Art of Fugue.

## Authoring guide

The contract for anyone, human or agent, adding music. The sample uses the
TypeScript seed format; an import may use it too, or plain SQL against
`data/amusic.sqlite`. Same rules either way.

**Start from the work.** Identify the composition, its structure, and every
recording of it or of its parts among the source tracks. Never start from an
album.

**Identity and reuse.** Every thing is a row in its kind's table with a
prefixed random id (`cmp_…`, `rec_…`, `spn_…`, `med_…`, `psn_…`, `grp_…`,
`tag_…`). Give people and groups a handle (works only when one is genuinely
useful); look things up by handle before creating them. Full names in natural
order with a surname-first `sort_name` for people and groups alike; iTunes
spellings as extra handles, normalised to `[a-z0-9_]`. Say "group", not
"ensemble".

**Comps.** Canonical title in the original language; catalog, opus, key,
dates and nickname go in properties, not the title, unless the nickname is how
the work is known. Children are the score's structure, as deep as the score
warrants, never a level invented because a recording splits it that way; each
child gets a `sort_order` (use `sortKeys(n)` for a fresh list).
`composed_by` links on the root; text authors as `words_by` with the label
saying poet, librettist or lyricist; traditional material tagged `traditional`
with no composer. One form tag, an era tag for classical, `key=`, `opus=`,
`catalog=`, `composed=`, `language=` properties when known, plus theme and
instrumentation tags that are not already implied. Movements carry their
part-type tag and their own key when it differs.

**Recs.** One per performance. The name is performers and year:
`"Rattle / Berlin Philharmonic, 2002"`. People and groups attach by link:
`conducted_by`, `performed_by`, `soloist`, `sung_by`, `led_by`, `narrated_by`,
with instrument, voice type or character in the label. Properties:
`recorded=` for the session year, `label=`. Tags: `live` or `studio`, `hip` (historically informed performance) or
`period_instruments`, `mono`, `cover`, `arrangement`, `excerpt`, `incomplete`
plus `missing_tracks` when the library lacks parts, `reference_recording`
sparingly, `needs_review` whenever you guessed.

**Spans.** One per source track in the common case, `start_sample = 0`,
`end_sample = NULL`, `comp_id` the comp that track performs, `name` left NULL. Several comps on
one track: several spans on one media with boundaries proportional to typical
section lengths when you know them and evenly spaced when you don't, every
span after the first tagged `boundary_estimated`. One comp over several
tracks: several spans with the same comp next to each other. Non-musical
material that belongs to the performance: a span with no comp, a `name`, and
one of `applause`, `spoken_intro`, `narration`, `intermission`, `tuning`,
`encore`. Write a rec's spans in one go (`replaceRecSpans`) and let the
triggers check you.

**Media.** One media row per file, with `name` = the track title,
`duration_samples = round(totalTimeMs × sampleRate / 1000)`, codec and
container from the iTunes kind, and `itunes_id`, `album`, `disc`, `track` and
`released` as properties. The same performance on two albums is one rec; the
second file gets a `same_performance_as` link to the first.

**Honesty.** iTunes fields are evidence. Correct them and say so in `description`.
Omit what you don't know. Tag what you guessed. Strip performer
disambiguators from comp titles; they belong to the rec.

**Format.** Prefer the seed format in `src/seed/types.ts` over raw SQL: one
line per track, credits as `{ who, role, detail }` which the builder turns
into links, tags and `key=value` properties in one `tags` list. The second
import batch showed that raw SQL costs five to ten times the tokens for the
same content.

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
comps, 45 recs, 152 spans, 148 media, 26 releases, 58 people, 16 groups, 4
new tags and 1 new role, applying cleanly with every trigger satisfied. It
reused the 18 people and 7 groups that already existed. Its judgement was
at or above the hand-curated sample: it corrected my brief on the Enigma
Variations, remapped the Rite of Spring's sections onto mistitled tracks by
duration, fixed BWV 1060 to BWV 1080, refused to credit choirs in a cantata
with no chorus, and flagged every fact it supplied from knowledge with
`needs_review`. Its mistakes were an era tag or two and a voice type.

The script targets the schema as it stood that day (integer ids, a credit
table, valued tags) and no longer applies; it is kept as the record.

What that says about the harness: judgement is not the bottleneck, output
format is. Most of the cost was emitting SQL at twenty lines per track; the
declarative seed format is closer to one line per track. Agents should emit
seed specs and let the builder make rows. The README-as-contract worked with
triggers as the safety net. Noise is handled well when the agent is told it
exists. The notes file it wrote was the most useful artefact for grading, and
`scripts/check-import.ts` catches structure but not judgement.

## Open questions

- **Alternative media for a span.** The same performance on two albums came up three times in twenty works. Today it is a `same_performance_as` link between the two files; playback will need to honour it.
- **Studio albums.** Is a pop studio album one rec with twelve spans (one session by the guide's definition) or twelve recs? The sample says twelve; the guide should decide.
- **Era tags** are chronological and stylistic at once. Debussy in 1890 and Allegri in 1638 both needed a note. Either add stylistic tags or state that era means date.
- **Handle curation.** People and groups take their seed keys as handles (`vpo`, `fs`, `part`); works have none unless given one. The import harness needs a rule for disambiguation (`bach` vs `cpe_bach`) and a review step, since handles are what people type.
- **Link types and property keys as configuration.** `LINK_TYPES` (with allowed end kinds and inverse readings) and `PROPERTY_DEFS` (with value types) are TypeScript constants today. They should become a global schema configuration the database can check.
- **Materialised effective tags.** The recursive CTEs are fine at this size; the Rust server may want a triggered `effective_tag` table for indexed search.
- **Cut points.** Estimated boundaries should be replaced by silence detection at import and a mark-while-listening tool in the UI.
- **Comp identity across the import.** Matching twenty spellings of "Symphony No.5 in C minor, Op.67" to one comp is the harness's job; extra handles and the `itunes_id` property on media are its hooks.
