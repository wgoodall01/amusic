# amusic

A music library built around **compositions and recordings**, not albums.

Most music software treats the album as the unit and the track as the atom.
Classical music has neither: a symphony has movements, an opera has acts and
scenes, and the same work exists in many recordings, each worth having. This
is a library that knows that, for a collection of about 12,000 tracks.

The design is [`schema.sql`](schema.sql). There is no code yet.

## Music

| | |
|---|---|
| **comp** | A piece of music, or a part of one. A tree: *Die Walküre* › Act I › Scene 3. A comp with no parent is a **work**. |
| **rec** | One performance, usually of one work: these people, this occasion. |
| **track** | One music file, at a position in a rec. |
| **track_comp** | Which comps a track plays, in order. |

One file normally plays one comp. If it plays several, we record which and in
what order, but not where each begins. If one comp runs over several files,
those tracks all point to it. A whole symphony on one file points to the
symphony. Applause points to nothing.

## Tags and attributes

Everything else we know is a **tagging**: a node, an optional attribute, and a
value. A node is a comp, rec, track or tag.

| node | attribute | value |
|---|---|---|
| Symphony No. 5 | | *symphony* |
| Symphony No. 5 | composer | *Gustav Mahler* |
| Symphony No. 5 | composed | 1902 |
| Trauermarsch | key | *C-sharp minor* |
| Solti / Chicago, 1970 | conductor | *Georg Solti* |
| *symphony* | | *orchestral* |
| *C-sharp minor* | | *minor* |
| *Gustav Mahler* | | *person* |
| *Gustav Mahler* | born | 1860 |

A **tag** (in italics) is what is said; an **attribute** is in what capacity.
Each attribute declares which kinds of node it applies to, whether its value is
a tag, text or a number, and whether a node can have more than one. Use a tag
for anything you might browse by, and text for one-offs like `BWV 988`.

**No attribute means "is a", and it chains.** A symphony is orchestral, so
Symphony No. 5 is too. That is worked out when queried; only the most specific
tag is stored. Tagging Symphony No. 5 *orchestral* as well is refused, and
tagging something *symphony* replaces an *orchestral* already there.

**With an attribute, it stops there.** Mahler was born in 1860; his symphony
was not. So a remark about a tag itself always needs an attribute: tag
*symphony* with a bare *needs review* and every symphony needs review.

## Querying

A track is described by its own taggings and name, and those of its rec, of the
comps it plays, of everything those contain, and of everything that contains
them. The view `track_fact` lists all of this, implied tags included.

A search is a set of conditions on `track_fact`; the result is a playlist.
"Mahler, conducted by Solti, in a minor key, not live":

```sql
SELECT t.path
FROM playlist p JOIN track t ON t.id = p.track_id
WHERE t.id IN     (SELECT track_id FROM track_fact WHERE value LIKE '%mahler%')
  AND t.id IN     (SELECT track_id FROM track_fact WHERE attr = 'conductor' AND value LIKE '%solti%')
  AND t.id IN     (SELECT track_id FROM track_fact WHERE attr = 'key' AND value = 'minor')
  AND t.id NOT IN (SELECT track_id FROM track_fact WHERE attr IS NULL AND value = 'live')
ORDER BY p.seq;
```

The view `playlist` puts tracks in listening order: by composer, then year
composed, then work, then rec, then position in the rec. Movements never play
out of order, and two recordings of a work never interleave.

## Ids

`cmp_VefX9kArbg1hm1w`: a type, then 15 base62 characters.

| part | size | |
|---|---|---|
| type | 3 letters and `_` | `cmp` `rec` `trk` `tag` `atr` |
| time | 7 characters | Unix milliseconds, zero-padded. Lasts until 2081. |
| random | 8 characters | 47.6 bits, from a secure source |

The alphabet is `0-9A-Za-z`, in that order, so ids sort by creation time to the
millisecond. They are case-sensitive: don't use them as file names on a Mac.

## Conventions

- A disc with two symphonies is two recs. A pop album or a live set is one rec,
  and plays in its own order.
- `composer` and `composed` go on the work, where `playlist` looks for them.
- The year goes in `composed` on a comp and `recorded` on a rec, never a shared
  `year`: a track has the facts of both.
- Tag people only *person* or *group*. Tag Bernstein *composer*, and everything
  he conducted matches it.
- Tag names are unique: *John Williams (guitarist)*.
- Two copies of the same performance: import one.
- Anything guessed gets `status` = *needs review*, with the reason in `notes`.

## Open questions

- **Several recordings of one work.** A search for Kreisleriana plays all three,
  back to back. Should it pick one?
- **Spelling.** `dvorak` doesn't find `Dvořák`. Fold accents in the app, or store
  aliases?
