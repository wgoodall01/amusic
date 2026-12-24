# amusic

A music library built around **compositions and recordings**, not albums.

Most music software treats the album as the unit and the track as the atom.
Classical music has neither: a symphony has movements, an opera has acts and
scenes, and the same work exists in many recordings, each worth having. This
is a library that knows that. It is meant for up to about 100,000 tracks, 500
composers and 10,000 artists.

The design is [`schema.sql`](schema.sql). [`bench.py`](bench.py) searches a fake
library of that size, and shows how the app should build its SQL.

## Music

| | |
|---|---|
| **comp** | A piece of music, or a part of one. A tree: *Die Walküre* › Act I › Scene 3. A comp with no parent is a **work**. |
| **rec** | One performance of a work or a song: these people, this occasion. |
| **track** | One music file, at a position in a rec. |
| **track_comp** | Which comps a track plays, in order. |
| **release** | Optional. An album, single, EP or compilation: recs in order. |

One file normally plays one comp. If it plays several, we record which and in
what order, but not where each begins. If one comp runs over several files,
those tracks all point to it. A whole symphony on one file points to the
symphony. Applause points to nothing.

A rec can be on any number of releases. Fourteen editions of *1989* are fourteen
releases that share most of their recs; the re-recorded *Taylor's Version* has
new recs of the same comps. Many recs are on no release: we don't know where
they came from, or don't care.

## Tags and attributes

Everything else we know is a **tagging**: a node, an optional attribute, and a
value. A node is a comp, rec, track, release or tag.

| node | attribute | value |
|---|---|---|
| Symphony No. 5 | | *symphony* |
| Symphony No. 5 | composer | *Gustav Mahler* |
| Symphony No. 5 | year | 1902 |
| Trauermarsch | key | *C-sharp minor* |
| Solti / Chicago, 1970 | conductor | *Georg Solti* |
| Solti / Chicago, 1970 | year | 1970 |
| 1989 (Deluxe) | | *album* |
| 1989 (Deluxe) | artist | *Taylor Swift* |
| *symphony* | | *orchestral* |
| *C-sharp minor* | | *minor* |
| *Gustav Mahler* | | *person* |
| *Gustav Mahler* | born | 1860 |

A **tag** (in italics) is what is said; an **attribute** is in what capacity.
Each attribute declares which kinds of node it applies to, whether its value is
a tag, text or a number, and whether a node can have more than one. It can also
name a tag that every value must imply: `composer` takes only a *person*, so
`composer` = *symphony* is refused. Use a tag for anything you might browse by,
and text for one-offs like `BWV 988`.

**No attribute means "is a", and it chains.** A symphony is orchestral, so
Symphony No. 5 is too. That is worked out when queried; only the most specific
tag is stored. Tagging Symphony No. 5 *orchestral* as well is refused, and
tagging something *symphony* replaces an *orchestral* already there.

**With an attribute, it stops there.** Mahler was born in 1860; his symphony
was not. So a remark about a tag itself always needs an attribute: tag
*symphony* with a bare *needs review* and every symphony needs review.

## Searching

The music, the performance and the release are searched separately. So `year` is
when a comp was written, when a rec was recorded, and when a release came out.

- A comp has its own taggings, and those of every comp above it.
- A track has its own taggings, and those of its rec. Not those of its comps.
- A search finds comps for which every music condition holds, then the tracks
  that play them, a part of them, or a whole that contains them. Those must also
  meet every performance condition.
- Release conditions must all hold for one release that the rec is on. Recs don't
  inherit from releases: a 1957 recording on a 2008 compilation is still from 1957.
- A bare word like `bernstein` can match a tag or a name in any of the three.

There are no views. The app builds each query:

1. It keeps all tags in memory, and turns each condition into a list of tag ids:
   *minor* becomes the ids of *minor*, *C minor*, *C-sharp minor* and so on.
2. It starts from the condition whose tags are used least, and walks from there
   to comps, releases or tracks. It tests the other conditions only on those.

"Mahler, in a minor key, not live" comes out like this, with a JSON list of ids
for each `:name`:

```sql
WITH RECURSIVE
base(id) AS (            -- everything by Mahler, and its parts
  SELECT node_id FROM tagging
  WHERE attr_id = :composer AND tag_id IN (SELECT value FROM json_each(:mahler))
  UNION SELECT c.id FROM base CROSS JOIN comp c ON c.parent_id = base.id),
heard(id) AS (           -- the minor ones, and what contains them
  SELECT id FROM base b WHERE EXISTS (
    WITH RECURSIVE a(id) AS (
      SELECT b.id UNION ALL
      SELECT c.parent_id FROM a CROSS JOIN comp c ON c.id = a.id WHERE c.parent_id IS NOT NULL)
    SELECT 1 FROM a CROSS JOIN tagging g ON g.node_id = a.id
    WHERE g.attr_id = :key AND +g.tag_id IN (SELECT value FROM json_each(:minor)))
  UNION SELECT c.parent_id FROM heard CROSS JOIN comp c ON c.id = heard.id WHERE c.parent_id IS NOT NULL)
SELECT DISTINCT t.id
FROM heard CROSS JOIN track_comp tc ON tc.comp_id = heard.id CROSS JOIN track t ON t.id = tc.track_id
WHERE NOT EXISTS (SELECT 1 FROM tagging g WHERE g.node_id IN (t.id, t.rec_id)
                  AND g.attr_id IS NULL AND +g.tag_id IN (SELECT value FROM json_each(:live)));
```

`CROSS JOIN` and `+` hold SQLite to that order. Without them it can pick plans
hundreds of times slower.

**Listening order.** Each rec is filed in one of two ways, in one alphabetical list:

- **By album**, if it is on a release with an `artist`: artist, release year,
  release, position on it. If there are several, the earliest counts.
- **By work**, otherwise: composer, year, work, rec. The work is the first one the
  rec plays.

A rec always stays together. So movements never play out of order, and two
recordings of a work never interleave.

To play one particular release, skip all this and follow its own positions.

## Ids

`cmp_0VefX9kArbg1hm1w`: 20 characters, a type and then base62.

| part | size | |
|---|---|---|
| type | 3 letters and `_` | `cmp` `rec` `trk` `rel` `tag` `atr` |
| time | 8 characters | Unix milliseconds, zero-padded. Lasts for 6,900 years. |
| random | 8 characters | 47.6 bits, from a secure source |

The alphabet is `0-9A-Za-z`, in that order, so ids sort by creation time to the
millisecond. They are case-sensitive: don't use them as file names on a Mac.

## Conventions

- A disc with two symphonies is two recs. An album of twelve songs is twelve recs,
  and a release that puts them in order.
- Give a release an `artist` only if it should play as an album. Leave it off
  classical discs and various-artists compilations.
- Make a release only for something that was really released, not for a home-made
  grouping like *Beethoven, Symphonies*. Tie editions together with `edition of`.
- A release lists whole recs. One movement on a highlights disc is its own rec,
  tagged *excerpt*.
- A comp's `composer` and `year` go on the work, where
  the listening order looks for them.
- Tag people only *person* or *group*. Tag Bernstein *composer*, and everything
  he conducted matches it.
- Tag names are unique: *John Williams (guitarist)*.
- Two copies of the same performance: import the better file, as one rec on both
  releases.
- Anything guessed gets `status` = *needs review*, with the reason in `notes`.

## Open questions

- **Several recordings of one work.** A search for Kreisleriana plays all three,
  back to back. Should it pick one?
- **Spelling.** `dvorak` doesn't find `Dvořák`. Fold accents in the app, or store
  aliases?
