# amusic

A music library built around **compositions and recordings**, not albums.

Most music software treats the album as the unit and the track as the atom.
Classical music has neither: a symphony has movements, an opera has acts and
scenes, and the same work exists in many recordings, each worth having. This
is a library that knows that, for a collection of about 12,000 tracks.

The design is [`schema.sql`](schema.sql). There is no code yet.

## Model

| | |
|---|---|
| **comp** | A piece of music, or a part of one. A tree: *Die Walküre* › Act I › Scene 3. A comp with no parent is a **work**. |
| **rec** | One performance, usually of one work: these people, this occasion. |
| **track** | One music file, at a position in a rec. |
| **track_comp** | Which comps a track plays, in order. |
| **tag** | A `key=value` fact, put on a comp or a rec. |

```
comp  Symphony No. 5              composer=Gustav Mahler  form=symphony  composed=1902
       ├ 1 Trauermarsch           key=C-sharp minor
       └ 2 Stürmisch bewegt       key=A minor

rec   Solti / Chicago, 1970       conductor=Georg Solti  orchestra=Chicago Symphony
       ├ track 1  → Trauermarsch
       └ track 2  → Stürmisch bewegt
```

**Files and comps.** One file normally plays one comp. If it plays several, we
record which and in what order, but not where each begins. If one comp runs
over several files, those tracks all point to it. A whole symphony on one file
points to the symphony. Applause points to nothing.

**Tags are all the metadata there is.** People are tags too, and the key is the
role: `composer`, `conductor`, `soprano`, `violin`. A fact about the music goes
on the comp, at the highest level where it is true; a fact about the
performance goes on the rec. A key can have several values.

## Querying

A track has the tags and names of its rec, of the comps it plays, of everything
those contain, and of everything that contains them. So both tracks above match
`mahler`, `solti` and `symphony`. The view `track_fact` lists all of this.

A search is a set of conditions on `track_fact`; the result is a playlist.
"Mahler, conducted by Solti, not live":

```sql
SELECT t.path
FROM playlist p JOIN track t ON t.id = p.track_id
WHERE t.id IN     (SELECT track_id FROM track_fact WHERE value LIKE '%mahler%')
  AND t.id IN     (SELECT track_id FROM track_fact WHERE key = 'conductor' AND value LIKE '%solti%')
  AND t.id NOT IN (SELECT track_id FROM track_fact WHERE key = 'performance' AND value = 'live')
ORDER BY p.seq;
```

The view `playlist` puts tracks in listening order: by composer, then year
composed, then work, then rec, then position in the rec. Movements never play
out of order, and two recordings of a work never interleave.

## Conventions

- A disc with two symphonies is two recs. A pop album or a live set is one rec,
  and plays in its own order.
- `composer` and `composed` go on the work, where `playlist` looks for them.
- Two copies of the same performance: import one.
- Anything guessed gets `status=needs_review`, with the reason in `notes`.

## Open questions

- **Several recordings of one work.** A search for Kreisleriana plays all three,
  back to back. Should it pick one?
- **Broader tags.** `form=string quartet` doesn't match `chamber music` unless
  that is tagged too. A tag-implies-tag table would fix it.
- **Spelling.** `dvorak` doesn't find `Dvořák`. Fold accents in the app, or store
  aliases?
