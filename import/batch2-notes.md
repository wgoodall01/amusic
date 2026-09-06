# Batch 2 import notes

Source: `data/batch2-tracks.tsv` (160 iTunes records, 20 groups). Output: `import/batch2.sql`,
node ids 500000–500593. Applied cleanly to a scratch copy of `data/amusic.sqlite` with
`PRAGMA foreign_keys = ON` (foreign_key_check and integrity_check clean).

Rows added: 31 works / 149 comps, 45 recs, 152 spans, 148 media (+148 external_id,
148 release_item), 26 new releases (7 existing ones reused), 58 people, 16 ensembles
(4 ensemble_member rows), 133 credits, 121 aliases, 902 tag assertions, 4 new tags, 1 new role.
148 of the 160 tracks were used; 12 were skipped as noise (listed at the end).

Conventions followed: tag rows carry `source='agent'` for curation and `source='import'` for
release year/compilation flags copied straight from iTunes fields (mirroring `build.ts`).
People/ensembles/releases/media are created with `INSERT … SELECT … WHERE NOT EXISTS`
and referenced by name/title/(source, source_id) subselects, so re-applying against a
database that already has them reuses them. Tag lookups are bare subselects with a
NOT-EXISTS guard (not `INSERT OR IGNORE`), so a misspelt tag name would abort the script
rather than be silently dropped. Every tag was also validated against the `tag` table at
generation time.

## Vocabulary additions

- `country` (genre) — the Dixie Chicks album; `popular_song` alone implies only `pop`.
- `spoken_word` (genre) — the Kipling audiobook; nothing in the vocabulary covers readings.
- `short_story` (form) — part-type for individual Just So Stories.
- `dance` (form) — Dvořák's Slavonic Dances are a set of orchestral dances, neither a
  `suite` (implies classical suite form) nor `variations`. No implication, so tagging a
  work `dance` does not make it a `movement`.
- role `author` (comp) — Kipling wrote prose; `poet`/`librettist`/`lyricist` all mean a
  text that was set to music.

## Per work

### Allegri — Miserere mei, Deus (`allegri-miserere`, 2 tracks)
One work, no children, one rec "The Sixteen / Christophers". Both files are the same
Sixteen performance per the batch brief: the lossless 2007 *Renaissance Masterpieces* copy
carries the span; the 2003 AAC copy on the existing release *Palestrina, Allegri and Lotti
(The Sixteen)* is media + release_item only (no alternative-media concept). The two files
differ by 16 s (12:01 vs 12:17), presumably trimming, not verified: `needs_review`.
Tagged `renaissance` although composed c. 1638 (style and cataloguing), explained in notes.
Session year and label unknown, omitted.

### Bach — Die Kunst der Fuge, BWV 1080 (`bach-art-of-fugue`, 26 tracks → 23 used)
Modelled in 1751-print order: Contrapunctus I–XI, XII and XIII each with Rectus/Inversus
children, four canons, the unfinished Contrapunctus XIV, and the appended chorale
"Vor deinen Thron" (BWV 668a, noted as not part of the cycle). The print's alternative
Contrapunctus a 4 (10a) and the two-keyboard arrangement of XIII are omitted.

- Emerson String Quartet (22 tracks): tagged `arrangement` (open-score work realised for
  quartet), `label=Deutsche Grammophon`; session year not in the data. The disc carries the
  Canon per Augmentationem in Contrario Motu **twice** (track 12, 5:18, titled
  "…Contrapuncuts XII a4", and track 20, 6:53). Both spans point at the one canon comp and
  are tagged `needs_review`; I believe one is the print version and one the autograph
  version but have not verified which.
- Swingle Singers "Fugue in D minor, BWV1060 (The Art of Fugue)": BWV 1060 is the C minor
  double-harpsichord concerto, so the catalog is wrong; the piece is Contrapunctus IX from
  BWV 1080 (2:17, matching the Emerson's 2:14). Rec `vocalese excerpt recorded=1963
  label=Philips needs_review` — the year and the Contrapunctus IX identification are from
  memory of *Jazz Sébastien Bach*, not from the data. Not `a_cappella` (1963 line-up used
  bass and drums).
- Skipped: the three Swingle WTC fugues (BWV 871, 850, 874).

### Bach — Ich habe genug, BWV 82 (`bach-bwv82`, 15 tracks, 3 recordings)
Five movements (aria/recit/aria/recit/aria), keys C minor / E flat / C minor, `bass_voice`,
`written_for=Feast of the Purification`, text author unknown so no poet credit.

- Fischer-Dieskau (album "Bach, Cantatas", no year, artist "Fischer-Dieskau, Krebs, Jung,
  Lehmann"): credit F-D only. Probably the 1951 Ristenpart/DG recording but conductor,
  orchestra and year are not asserted. `needs_review`.
- Herreweghe (1997, artist "Choeur De La Chapelle Royale"): BWV 82 has no chorus, so the
  ensemble credit "La Chapelle Royale" can only mean the orchestra; soloist not in the data,
  not guessed. `label=Harmonia Mundi` from the ensemble's association. `needs_review`.
- Gardiner, Cantata Pilgrimage 2000 (existing release *Bach Cantatas (Gardiner)*): credits
  Gardiner + English Baroque Soloists; the Monteverdi Choir (album artist) does not sing in
  this cantata; bass soloist not asserted. Tags match the existing BWV 140 pilgrimage rec.
- Awkward: the F-D and Herreweghe tracks share the synthetic album title "Bach, Cantatas"
  (track 6–10 of 18 with no disc number vs. 1–5 of 5), so per the find-or-create rule they sit
  on one release row with `released=1997`.

### Britten — War Requiem, Op. 66 (`britten-war-requiem`, 6 tracks)
Six movements tagged with their liturgical part-types. Tagged `requiem` (like Verdi's) since
it sets the Missa pro defunctis text; two `language` values (Latin, English); Wilfred Owen
credited `poet`. Rec "Rattle / CBSO, 1983", `label=EMI`. iTunes names only Rattle, CBSO and
CBSO Chorus; I added the soloists Söderström / Tear / Allen from knowledge of the EMI release
and tagged `needs_review` so the booklet can confirm. Boys' choir not credited.

### Copland — Appalachian Spring (`copland-appalachian`, 2 tracks)
Modelled as the 1945 concert suite with its eight tempo sections (the score's divisions, with
Copland's own scene descriptions as titles). Both recordings are single files → span on the
work root, `single_track`. Orpheus Chamber Orchestra = the 13-instrument version
(`chamber_orchestra`, DG). The second track's album artist is the whole Sony box; Copland's
1970 Columbia suite recording was with the LSO, so credits Copland (conductor) + LSO,
`recorded=1970 label=Columbia needs_review`. iTunes composer "Copland" correct; person alias
"Aaron Copeland" added for the misspelling. Box tagged `compilation`.

### Debussy — Suite bergamasque (`debussy-suite-bergamasque`, 6 tracks → 5 used)
Four movements with keys; `catalog=L 75`, `composed=1890`, `late_romantic` (1890; the
vocabulary has no impressionist tag). Martin Jones complete rec (`label=Nimbus`). Swingle
Singers "Clair De Lune, L 32" → excerpt rec on the Clair de lune comp, `vocalese a_cappella
excerpt`; "L 32" is not a number the piece carries (noted). Skipped: Préludes II/7 "La
terrasse des audiences du clair de lune" (a different work).

### Dixie Chicks — Wide Open Spaces (`dixie-chicks-wide-open-spaces`, 12 tracks)
Twelve works, twelve recs (one rec per song, matching the sample's convention for pop
albums rather than one rec for the album). Each writer in the multi-author composer strings
is a `composer` credit (country credits are not split music/words). Work tags
`popular_song country language=English`; `love_song` on three obvious ones; `composed=`
only where confident (Loving Arms 1973, Give It Up or Let Me Go 1972, Am I the Only One
1993). Rec tags `studio label=Monument country`, `cover` on Loving Arms (Tom Jans), Am I the
Only One (Maria McKee) and Give It Up or Let Me Go (Bonnie Raitt); other songs may also be
covers but I did not assert it. Session year (1997) not asserted. Ensemble "Dixie Chicks"
with members Maines / Seidel / Robison and aliases "The Chicks", Seidel → Maguire,
Robison → Strayer. Titles case-normalised ("I'll Take Care of You", "Am I the Only One
(Who's Ever Felt This Way)") with iTunes spellings as aliases.

### Dvořák — Slavonic Dances, Op. 46 (`dvorak-slavonic-op46`, 6 tracks)
Eight dances modelled with key and dance type ("No. 5 in A major (Skočná). Allegro vivace");
Kubelík/BRSO rec has Nos. 1, 2, 3, 4, 6, 7 → `incomplete missing_tracks`. `dance` form tag
(new). Leading space in iTunes titles stripped. `label=Deutsche Grammophon`, session year not
asserted (1975 is the release year).

### Lennon–McCartney — Eleanor Rigby (`eleanor-rigby`, 3 tracks)
Beatles: one rec, Revolver file carries the span; the *1962-1966* copy (existing release)
is media + release_item only (both 128 kbps AAC; Revolver is the original album). George
Martin credited `arranger` (string octet); McCartney `singer`. Composer credits as in the
sample's Yesterday (Lennon "credited; written mainly by McCartney"). Peterson *Motions &
Emotions* → its own rec `cover instrumental_version orchestra recorded=1969 label=MPS` with
Ogerman arranger/conductor (same forces as the existing Yesterday rec; kept separate per
song). Side effect: `1962-1966` now carries both `released=1965` (existing) and
`released=1966` (this track's year) — same behaviour as `build.ts`.

### Elgar — Variations on an Original Theme, Op. 36 "Enigma" (`elgar-enigma`, 15 tracks)
The brief says "theme plus fourteen variations and a finale"; in the score Variation XIV
**is** the Finale (E.D.U.), so the work has fifteen sections = fifteen tracks. Children carry
the initials, tempo, dedicatee in notes, and keys (omitted for VII, unsure). Rec "Colin
Davis / LSO, 2007" `live recorded=2007 label=LSO Live venue=Barbican Hall`.

### Garland — In the Mood (`in-the-mood`, 3 tracks → 1 used)
Glenn Miller 1939 Bluebird recording: `historical_recording studio original_recording`,
ensemble "Glenn Miller and His Orchestra" + Miller as `leader`. Composer Joe Garland,
lyricist Andy Razaf (lyric not sung). Release *The Essential Glenn Miller* tagged
`compilation`. Skipped: two "I'm in the Mood for Love" (McHugh/Fields) tracks (Armstrong
1935, Peterson) — a different song.

### Kipling — Just So Stories (`kipling-just-so-disc1`, 13 tracks)
Work = the 1902 collection with all twelve stories as `short_story` children (six on this
disc, six listed so the collection is complete); author credit via new role `author`. One
rec, 13 spans: each story over two files, The Elephant's Child over three, as continuation
spans of the same comp. Observation flagged in notes and `needs_review`: the second file of
each story is only 40–115 s, which matches the poem that follows each story in the book, so
those tails are very likely the poems, not prose continuations. Kept as story spans (the
safer superset) until someone listens. iTunes artist "Rudyard Kipling" is the author, not the
reader; no narrator credit. Discs 2–3 not in this batch → `incomplete` (not `missing_tracks`,
since they may well be in the library).

### Pärt — Fratres (`part-fratres`, 2 tracks)
One work (open instrumentation; the version is a property of the performance), no children.
Kremer/Jarrett violin-and-piano rec `recorded=1983 label=ECM`; 12 Cellists of the Berlin
Philharmonic rec `label=ECM needs_review` (1983 or 1984, not asserted). Both on the existing
release *Pärt, Misc* (the ECM *Tabula Rasa* album).

### Vaughan Williams — Symphony No. 5 in D major (`rvw-symphony-5`, 8 tracks)
Four movements; "Moderator" typo fixed; "(Slatkin)" stripped from comp titles. Slatkin /
Philharmonia (`label=RCA`, year not asserted) and Previn / LSO (`recorded=1971 label=RCA
needs_review` — session year from knowledge of the 1968–72 cycle; iTunes 2003 is the box
reissue). Release *Vaughan Williams, Symphonies* gets both `released=1990` and `2003`.

### Schubert — Symphony No. 5 in B flat major, D. 485 (`schubert-symphony-5`, 8 tracks)
Four movements with keys; "Allegro Con Molto" → "Allegro molto". Solti / VPO (`label=Decca`)
and Goodman / Hanover Band (`hip label=Nimbus`). Session years not asserted.

### Gruber / Mohr — Stille Nacht, heilige Nacht (`silent-night`, 7 tracks, 6 recs)
Not traditional: Gruber (music, 1818) and Mohr (words, 1816) credited; the Crosby track's
"Traditional" and the empty fields are corrected. `carol nativity language=German`. Recs
sung in English carry `language=English` on the rec.

- Crosby / Ken Darby Singers / Trotter (existing release *White Christmas*): 1942 or 1947
  take not established → no `recorded=`, `needs_review`.
- Kenny Burrell 1966 (Cadet): `instrumental_version jazz guitar`.
- Chanticleer ×3 files, 2 recs: the trilingual 3:19 *Sing We Christmas* (1995) track and the
  3:22 track on the 2008 compilation *Our Heart's Joy* are taken to be the same recording
  (by duration only → `needs_review`); the 256 kbps compilation file carries the span, the
  130 kbps original is media-only. *Let It Snow* (2007, 4:07) is a different arrangement →
  second rec.
- King's College / Cleobury 1984 (`label=EMI`).
- Sinatra 1957 (existing release), Jenkins arranger/conductor, mirroring the sample's
  White Christmas rec.

### R. Strauss — Vier letzte Lieder (`strauss-four-last-songs`, 10 tracks → 4 used)
Four songs with keys; poets Hesse (1–3) and Eichendorff (4) credited; `catalog=TrV 296
composed=1948 premiered=1950`, `twentieth_century` by date (idiom noted as late-romantic).
Norman / Masur / Leipzig Gewandhaus 1982, `label=Philips reference_recording`. Skipped: the
six Orchesterlieder on the same album (Opp. 10, 27, 37, 41) — real Strauss works but not the
Four Last Songs; listed below for a later batch.

### Stravinsky — Le Sacre du printemps (`stravinsky-rite`, 7 tracks)
Two parts (`act`) with 8 + 6 sections titled in French (English aliases). Rattle / CBSO 1987
(EMI). Track mapping corrected from the titles: track 3 "Procession Of The Wise Elder"
(1:40) cannot be the Procession (already at the end of track 2); it is The Sage + Dance of
the Earth. Track 6 "Glorification…" (6:04) also holds Évocation and Action rituelle des
ancêtres. Tracks 1, 2, 3, 6 are split into 3/3/2/3 spans with evenly spaced boundaries,
`boundary_estimated` on 7 spans. 14 spans over 7 files, complete.

### Tallis — Spem in alium (`tallis-spem`, 1 track)
Forty-part motet, `renaissance a_cappella language=Latin composed=1570`. Tallis Scholars /
Phillips, `label=Gimell needs_review` (the recording is from the 1980s, on a 2004 compilation
tagged `compilation`; year not asserted).

### Tchaikovsky — The Nutcracker Suite, Op. 71a (`tchaikovsky-nutcracker`, 8 tracks)
Score structure I / II a–f / III: Ouverture miniature, "Danses caractéristiques" node with six
children, Valse des fleurs; French titles with English aliases, keys tagged. Levine / VPO,
`label=Deutsche Grammophon`, session year not asserted. Modelled as its own work (Op. 71a),
not as a child of the ballet.

## Skipped tracks (12)

| persistentId | track | why |
|---|---|---|
| E8426EB0DB83A492 | Swingle Singers, Fugue No.5 in D major, BWV874 | WTC II — not the Art of Fugue |
| F69BB6D6382FC473 | Swingle Singers, Fugue No.2 in C minor, BWV871 | WTC II — not the Art of Fugue |
| 5294B0E6FEFBCB5F | Swingle Singers, Fugue No.5 in D major, BWV850 | WTC I — not the Art of Fugue |
| EB76C496386424D8 | Martin Jones, Préludes 2e livre VII "La terrasse des audiences du clair de lune" | different work; matched "clair de lune" |
| CD4B257F9540885E | Louis Armstrong, I'm In The Mood For Love (1935) | different song (McHugh/Fields) |
| 09962FEE121DE58A | Oscar Peterson, I'm In The Mood For Love | different song (McHugh/Fields) |
| D2BB99BFF98DB0FD | Strauss, Zueignung, Op. 10 No. 1 | separate work (Orchesterlieder) |
| 78C58A380FDCB248 | Strauss, Cäcilie, Op. 27 No. 2 | separate work |
| 80FD4EFBAE5E3810 | Strauss, Morgen!, Op. 27 No. 4 | separate work |
| 96B60E153F1FFC32 | Strauss, Wiegenlied, Op. 41 No. 1 | separate work |
| 263B96AF0E9561A1 | Strauss, Ruhe, meine Seele!, Op. 27 No. 1 | separate work |
| D773ED96DC032519 | Strauss, Meinem Kinde, Op. 37 No. 3 | separate work |

The six Strauss songs are the Norman/Masur performances and belong in a later batch as
works of their own (Opp. 10, 27, 37, 41 as sets, each recording incomplete).

## What the schema or guide made awkward

- **Same performance on two albums** (Miserere, Eleanor Rigby, Chanticleer): no
  alternative-media concept, so the second file is a media + release_item row that no span
  reaches. It will not show up in playback or `rec_media`.
- **Synthetic iTunes album titles**: "Bach, Cantatas" merges two real albums; "Vaughan
  Williams, Symphonies" and "Schubert, Symphonies" mix discs from different years.
  Find-or-create by title puts them on one release with several `released=` values.
- **Per-song vs per-album recs for pop albums**: the guide's "one rec per performance"
  could read either way for a studio album; I followed the sample (one rec per song), so
  twelve Dixie Chicks recs share a title.
- **Open-instrumentation works** (Art of Fugue, Fratres): "arrangement" is the only
  performance tag that says "this instrumentation is a choice"; it slightly overstates the
  case, so it is used for the Emerson (with a note) and not for Fratres.
- **Spoken word**: needed a genre, a part-type and a credit role; and there is no way to
  say "this span is probably the poem, not the story" other than notes + `needs_review`.
- **Recording twice on one disc** (Emerson's two canons): two non-adjacent spans on one
  comp within a rec is legal but the guide only anticipates adjacent split spans.
- **Era tags** are stylistic and chronological at once; Debussy 1890 (`late_romantic`),
  Strauss 1948 (`twentieth_century`) and Allegri 1638 (`renaissance`) each needed a note.

## Top uncertainties (all tagged `needs_review`)

1. Emerson Art of Fugue tracks 12 and 20: which version of the Canon per Augmentationem
   each is, and whether they should be two comps.
2. Same-performance identifications by duration alone: the two Sixteen Miserere files
   (16 s apart) and the two Chanticleer "Silent Night" files (2.6 s apart).
3. Credits supplied from knowledge of the release rather than the data: War Requiem
   soloists (Söderström/Tear/Allen), Copland/LSO 1970, Previn `recorded=1971`,
   Swingle `recorded=1963` + Contrapunctus IX; and the Kipling "Part 2 = poem" hypothesis.
