# Tagging a batch of songs

You are given some songs from an iTunes library. Work out what they are, and describe them in
one JSON file, a **batch**. A script checks it, a person reviews it, and then it is imported.

Read the "Metadata" part of [`README.md`](README.md) first. It explains comps, recs, tracks,
releases, tags and attributes, and this document doesn't repeat it. The tags and attributes
that exist are in [`vocabulary.py`](vocabulary.py).

## Your files

| | |
|---|---|
| `data/batches/NAME.songs.jsonl` | Your songs, one per line, by album and in album order. Don't change it. |
| `data/batches/NAME.json` | The batch. You write this, and nothing else. |

Your instructions give you the NAME. Other agents may be working on other batches, so stay
out of their files, and leave the scripts, the schema and the library alone.

## Steps

1. Read every song. Sort out which works there are, then which performances of each.
2. Write the batch. If there are many songs, start with a few works and check those.
3. Dry run it, and fix what it finds:

   ```sh
   uv run import_batch.py data/batches/NAME.json
   ```

   An **error** must be fixed. While there is one, nothing can be imported. A **warning** is
   something to look at: fix it if it is a mistake, and leave it if it is right as it is. Never
   invent a fact to silence a warning.
4. When there are no errors, run it with `--show`, and read all of it. It prints each song next
   to what you say it plays. This is where a movement in the wrong place shows up.
5. Stop there, and report. **Don't use `--yes`**, which imports the batch, unless your
   instructions say so.

## The batch

[`batch.schema.json`](batch.schema.json) defines the format exactly. This is a small one:

```json
{
  "v": 1,
  "about": "Two movements of the organ version of L'Ascension.",
  "tags": [
    {"kind": "person", "name": "Olivier Messiaen", "sort_name": "Messiaen, Olivier"},
    {"kind": "person", "name": "Olivier Latry", "sort_name": "Latry, Olivier"}
  ],
  "comps": [
    {
      "ref": "ascension-organ",
      "name": "L'Ascension (organ)",
      "tags": ["type:suite", "genre:classical", "period:modern", "instrument:organ"],
      "attrs": {"composer": "person:Olivier Messiaen", "composed": "1934"},
      "parts": [
        {"name": "Majesté du Christ demandant sa gloire à son Père"},
        {"name": "Alléluias sereins d'une âme qui désire le ciel"}
      ]
    }
  ],
  "recs": [
    {
      "name": "Latry, 2002",
      "attrs": {"soloist": "person:Olivier Latry", "recorded": "2002"},
      "tracks": [
        {"song": "36DBE2CEAA7B1BD5", "plays": ["ascension-organ/1"]},
        {"song": "5FB7EE434F123831", "plays": ["ascension-organ/2"]}
      ]
    }
  ]
}
```

- **A tag** is written `kind:name`, as in `person:Olivier Latry`. One with no kind is just its
  name: `live`.
- **`attrs`** has a value for each attribute, or a list of them.
- **A note** goes on any tag or value, if there is something to add:
  `{"tag": "needs review", "note": "..."}` in `tags`, `{"value": "person:Rita Streich", "note": "Zerbinetta"}`
  in `attrs`.
- **`plays`** lists comps: a work's `ref`, then the position of the part, counting from 1.
  `walkuere/1/3` is the third scene of the first act.
- **`releases`** lists real albums, and the `ref`s of their recs in order.
- **`skip`** is for songs that shouldn't be imported, each with a reason. Every song must be on
  exactly one track, or skipped.

## What you may say

- **About a work**, add well-known facts even if the library doesn't have them: composer, date,
  opus and catalog numbers, key, period, instruments, the names of its movements.
- **About a performance**, say only what the library says. You may use what you know to make sense
  of it: which of the singers it names is the soprano, or that two spellings are one person.
  Don't add performers or dates it doesn't mention. The one exception is correcting a wrong date, below.
- **If you aren't sure**, leave it out. If it matters, tag the thing *needs review*, with a note
  that says what is in doubt.
- **If a date in the library is clearly wrong**, of a work or of a performance, correct it only if the
  right one is well documented, and say so in a note on the date itself, in these words:
  `{"value": "1958", "note": "Originally 1965, corrected to 1958 on import"}`. If you know it is wrong
  but not what is right, leave the date out.
- **If something else is clearly wrong**, put what is right, and the library's version in a note.
  Fix spelling and accents without a word.
- **Don't build anything around bad data.** One strange track is a note in `about`, not a new kind
  of tag.

## How to say it

**Works**
- Name a work as a listener would: `Symphony No. 5`, `Kreisleriana`, `Die Walküre`. Leave out the
  composer, opus and key: they have places of their own.
- Name a part without its number, since it has a position: `Trauermarsch`, not `1. Trauermarsch`.
  Use the original language, and one name for each part however the recordings spell it. If all it
  has is a tempo, that is its name.
- List all the parts of a work, even if some aren't played, if you are sure of them.
- **An opera** goes down to scenes: `Die Walküre` › `Act I` › `Scene 3`. If it has no scenes, stop
  at acts. A track named after a line of text plays the scene the line is in, so many tracks can
  play one scene. The line isn't a comp.
- **An opera's preludes** are parts of their own, before the scene they lead into: `Act I` › `Prelude`,
  then `Scene 1`. List one wherever the score has one, even if no track is only the prelude. Use the
  work's own word for it, such as `Vorspiel`. An overture comes before `Act I`, as a part of the opera.
- **Tracks aren't always parts.** *Verklärte Nacht* is one movement that some discs cut in five.
  Those five tracks all play the work itself.
- **An arrangement** is a work of its own, with an `arranger`, and named so you can tell: `L'Ascension
  (organ)`. That goes for the composer's own, too. A jazz or pop performance of a song is not an
  arrangement, just a rec.
- **A song** from a show that has had a life of its own, like *Summertime*, is a work, with the show in
  its `notes`. An excerpt from an opera, sung as written, plays that scene of the opera, and its rec
  is tagged `excerpt`.
- **Talk about music** is a comp too, by whoever wrote it, tagged `commentary`.

**What goes on a work**
- `composer`, `composed`, a type, and a period if it is classical. Add the opus, catalog number,
  key and instruments if you know them.
- A key goes on a part if parts differ.
- `type:song` is for any popular or jazz tune, with words or without.
- If no type fits, leave it out. The dry run will warn you, and that is fine.
- `type:cycle` is for pieces meant to be played together, like *Kreisleriana* or *Vingt Regards*. A
  `type:suite` is a work called that, or a set of dances or of movements from something bigger.
- An arrangement has the type of what it arranges. Its `arranger` already says that it is one.
- Say `genre:classical` only if the type doesn't imply it, as with a concerto, a suite or a cycle, or
  if there is no type.

**Recs**
- One performance of one work, on one occasion. The same people on another day are another rec.
- Name it by who and when: `Solti / Chicago, 1970`, `Argerich, 1983`. The date is left off if unknown.
- `conductor`, and `soloist` for whoever is out in front in classical music: a pianist on their own, a
  concerto's violinist, the singers in an opera, each with their role as the note. Everyone else is a
  tag with no attribute: orchestras, choirs, quartets, and all jazz and pop artists.
- Genre goes on the rec for jazz, pop and rock.
- `recorded` is a year in the title or comments, or else the song's `year`. But `year` is often when
  a disc came out. If it plainly can't be right, such as 2011 for Louis Armstrong, leave it out.
- Tag what sets it apart: `live`, `alternate take`, `excerpt`.

**Releases**
- Only for something that was really sold as one, usually pop and jazz. *Revolver* is one. *Messiaen,
  Orchestral Works* is a folder somebody made, and isn't.

**New tags**
- Look for an existing one first. The dry run warns about new tags that look like others.
- People and groups: add whoever you need, by their usual full name in English, as in *Berlin
  Philharmonic* and *Vienna Philharmonic*. Leave out titles like *Sir*. Give people a `sort_name`.
- Anything else: add one only if you'd expect to browse by it, and several works could have it. Give
  it `implies` if it always means something broader.
- If another batch may need the same tag, add it anyway. The one that is imported second is told it
  exists.

## Your report

Keep it short, since a person reads several:

1. How many works, recs and tracks, and any songs you skipped.
2. New tags that aren't people or groups, and why each is needed.
3. What you are least sure of.
4. Anything the format or these instructions couldn't express. We are still designing this, so say
   where it didn't fit rather than working around it.
