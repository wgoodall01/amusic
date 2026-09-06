# Batch 2 grade

Grader: automated `bun scripts/check-import.ts import/batch2.sql` (applies to a scratch copy of
`data/amusic-baseline.sqlite`) plus a manual read of `import/batch2-notes.md` and spot checks of
the SQL and the resulting rows. The import has NOT been applied to `data/amusic.sqlite`.

## Cost

| | |
|---|---|
| Subagent tokens | 231k |
| Tool calls | 22 |
| Wall clock | 20 min |
| Output | 3,070 lines SQL + 264 lines notes |
| Tracks handled | 148 of 160 (12 correctly skipped as noise) |
| Tokens per track | ~1,560 |

## Mechanical correctness: pass

- Applies cleanly with foreign keys on; `integrity_check` ok; every trigger satisfied on 152 spans.
- Reused 18 existing people and 7 existing ensembles/releases by name instead of duplicating
  (Rattle, Solti, Gardiner, Fischer-Dieskau, Vienna Philharmonic, The Sixteen, Swingle Singers…).
  No real duplicate person or ensemble was created.
- Every rec has spans, a title and (bar one) credits; every media row is on a release and has
  sample rate and duration; the three media rows with no span are the same-performance
  duplicates the brief asked it to handle that way.
- 4 new tags (`country`, `spoken_word`, `short_story`, `dance`) and 1 new role (`author`), each
  justified in a comment. All defensible; `dance` is the weakest (a `dance_set` form or a bare
  `dances` might age better).

## Judgement: strong

Things it got right that the brief or the data got wrong:
- Enigma: corrected my brief. Variation XIV *is* the Finale; 15 sections, not 16.
- Rite of Spring: recognised that iTunes track 3 (1:40, "Procession of the Wise Elder") cannot be
  the Procession and is The Sage + Dance of the Earth, and that track 6 holds three sections.
  Remapped 14 sections onto 7 files. Durations check out against the score.
- Art of Fugue: BWV 1060 → BWV 1080, identified the Swingle track as Contrapunctus IX (flagged).
- Silent Night: Gruber/Mohr credited, "Traditional" corrected, 7 files → 6 recs (two Chanticleer
  files judged the same take by duration, flagged).
- BWV 82: no chorus in this cantata, so did not credit the Monteverdi Choir or "Choeur de la
  Chapelle Royale" as singers; text author unknown, so no poet credit; did not guess the
  Fischer-Dieskau conductor (artist string suggests Fritz Lehmann, not Ristenpart as it mused).
- Kipling: noticed that each story's "Part 2" file is 40–115 s and hypothesised it is the closing
  poem. Kept the safe reading, flagged it.
- Skipped 12 noise tracks with correct reasons; flagged the 6 Strauss Orchesterlieder as real
  works for a later batch.

Facts it supplied from knowledge, all tagged `needs_review`, all of which I believe are correct:
War Requiem soloists Söderström/Tear/Allen (EMI 1983); Copland/LSO 1970 Columbia; Previn RVW 5
recorded 1971; Rattle Rite 1987; Kremer/Jarrett Fratres 1983; Enigma Davis/LSO Live 2007 Barbican;
George Martin string octet; Dixie Chicks song years.

## Errors and quibbles

1. **Era tags are shaky in three places** and the agent knew it: Allegri 1638 tagged `renaissance`
   (should be `baroque`), Debussy 1890 `late_romantic` (no better tag exists; the vocabulary needs
   `impressionist` or should treat era as chronological only), Strauss 1948 `twentieth_century`
   (fine chronologically, odd stylistically). Vocabulary problem more than agent problem.
2. **Evenly spaced boundary estimates are far from the truth** where section lengths are known
   to be very unequal (Rite: Le Sage ≈ 0:20 vs Danse de la terre ≈ 1:15, estimated 50/50). The
   guide said "evenly spaced"; a better rule is "proportional to typical durations when you know
   them, tagged `boundary_estimated` either way".
3. **Fischer-Dieskau credited as bass-baritone**; he is a baritone singing a bass cantata.
   Detail should be "baritone".
4. **Just So Stories work has no form-category tag** (`spoken_word` is a genre; `short_story`
   went on the children). Should carry a collection-level form tag; the vocabulary lacks one.
5. **Kipling rec has no credits** because the reader is unknown. Correct not to invent one, but a
   `needs_review` note naming the gap ("reader unidentified") would help the next pass. (It is
   tagged `needs_review`; the notes say so; the rec row does not.)
6. **Twelve Dixie Chicks recs share the title** "Dixie Chicks, Wide Open Spaces, 1998". Legal, and
   consistent with the sample's one-rec-per-song convention for pop, but the guide should say
   whether a studio album is one rec (it is one session/performance by the guide's definition)
   or twelve. I lean one rec per album with twelve spans; the agent followed the sample.
7. **SQL verbosity**: ~20 lines per track, every tagging row wrapped in `WHERE NOT EXISTS`.
   Correct, but this is where most of the 231k tokens went.

Nothing here is wrong in a way that would corrupt the database; every questionable fact carries
`needs_review`.

## What the experiment says about the eventual harness

- **Judgement quality is not the bottleneck; output format is.** The agent's decisions were at
  or above the level of the hand-curated sample. Its cost was dominated by emitting 3,070 lines
  of SQL. The same content in the declarative seed format (`src/seed/types.ts`) is roughly one
  line per track plus a few per work, i.e. 5–10× fewer output tokens, and the builder already
  turns that into rows with the invariants checked. Agents should emit seed specs, not SQL.
- **The README-as-contract works.** Zero schema violations on a first attempt, with triggers as
  the safety net. The guide needs three additions: proportional boundary estimates, the
  studio-album rec rule, and an explicit statement that era tags are chronological.
- **Noise in the input is handled well** when the agent is told noise exists. Keep saying so.
- **Same-performance-on-two-releases** came up three times in 20 works. The schema needs an
  answer (an `alternate` flag on a second media row per span, or a `media_variant` table)
  before the bulk import, or a lot of files will be unreachable from playback.
- **Grader gaps:** my title-disambiguator and duplicate-ensemble heuristics produced ~40 false
  positives on the first run (tightened since). An automated grader can catch structure, not
  judgement; the manual read of the notes file was where the real evaluation happened, and the
  notes file was the most valuable artefact the agent produced.
- **Next experiments:** same batch with a smaller model to see where judgement degrades; the
  seed-spec output format to measure the token saving; and batch sizing (20 works in one shot
  worked, but the agent spent tool calls re-checking what already existed, which a pre-computed
  "existing entities" list would remove).

> **Schema note (later the same day):** this script targets the schema as it stood at the time of the experiment (integer ids, a `credit` table, valued tags). The schema has since moved to prefixed string ids, links, boolean tags and properties, so `batch2.sql` no longer applies to the current database. It is kept as the record of the experiment; the conclusions stand.
