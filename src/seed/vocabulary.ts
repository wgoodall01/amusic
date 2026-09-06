/**
 * The vocabulary: tag categories, tags, aliases, implications; link types;
 * property keys.
 *
 * This is the curated part of the system. Tagging with an unknown tag, linking
 * with an unknown type, or setting an unknown property key throws, exactly so
 * that the vocabulary stays deliberate: a tag system rots when anyone can mint
 * tags casually.
 *
 * Tags are boolean. Facts with values (key, opus, composed year…) are
 * properties. People and groups attach through links.
 */
import type { AmusicDb, NodeKind } from "../db/db.ts";

export type ValueType = "text" | "integer" | "real";

type TagDef = [name: string, description?: string];

export const CATEGORIES: [name: string, description: string][] = [  // informational; stored on tag.category
  ["form", "What kind of piece it is: symphony, aria, jazz standard, movement…"],
  ["genre", "Broad tradition: classical, jazz, pop, folk…"],
  ["era", "Historical period of the composition"],
  ["instrumentation", "Forces required or used: orchestra, solo piano, string quartet…"],
  ["voice", "Voice types and vocal forces"],
  ["performance", "Facts about a particular recording: live, period instruments, cover, incomplete…"],
  ["theme", "Subject matter and occasion: sacred, christmas, love song, political…"],
  ["role", "What a person or group does: composer, pianist, conductor, orchestra…"],
  ["meta", "Bookkeeping: needs review, imported from iTunes, missing tracks…"],
];

export const TAGS: Record<string, TagDef[]> = {
  form: [
    // large forms
    ["symphony"], ["concerto"], ["piano_concerto"], ["violin_concerto"], ["sonata"], ["piano_sonata"],
    ["string_quartet", "Work for string quartet"], ["quartet", "Work for four players"], ["trio"],
    ["chamber_music"], ["variations", "Theme and variations"], ["suite"], ["dance_suite", "Baroque suite of dances"],
    ["opera"], ["music_drama", "Wagnerian through-composed opera"], ["oratorio"], ["mass"], ["requiem"],
    ["cantata"], ["motet"], ["passion"], ["song"], ["song_cycle"], ["lied", "German art song"], ["art_song"],
    ["organ_work"], ["keyboard_work"], ["fugue"], ["canon"], ["chorale"], ["chorale_prelude"], ["overture"], ["prelude"],
    ["ballet"], ["film_score"], ["main_theme", "Main theme of a film or show"],
    // popular forms
    ["jazz_standard"], ["popular_song"], ["rock_song"], ["folk_song"], ["protest_song"], ["spiritual"], ["hymn"], ["carol"],
    ["blues"], ["comic_song"], ["show_tune"],
    // parts of works
    ["movement"], ["act"], ["scene"], ["vocal_number", "A discrete number within an opera/oratorio"], ["aria"], ["arioso"], ["recitative"],
    ["accompagnato", "Accompanied recitative"], ["duet"], ["chorus_number", "A chorus within a larger vocal work"],
    ["sinfonia", "Instrumental opening/interlude in a vocal work"], ["pastorale"], ["variation"], ["theme_statement", "The theme of a set of variations"],
    ["scherzo"], ["adagio"], ["finale"], ["march"], ["funeral_march"], ["rondo"], ["minuet"], ["allemande"], ["courante"], ["sarabande"], ["gigue"], ["bourree"], ["gavotte"],
    ["kyrie"], ["gloria"], ["credo"], ["sanctus"], ["benedictus"], ["agnus_dei"], ["dies_irae"], ["offertorium"], ["lux_aeterna"], ["libera_me"],
    ["ludus"], ["silentium"], ["cycle", "A cycle of several works (the Ring)"], ["double_concerto"], ["chorale_fantasia"],
  ],
  genre: [
    ["classical", "Western art music, all eras"], ["jazz"], ["trad_jazz", "New Orleans / Dixieland revival"], ["bebop"], ["swing"], ["cool_jazz"],
    ["pop"], ["rock"], ["folk"], ["traditional", "Anonymous / folk origin, no known composer"], ["cabaret"], ["soundtrack"], ["holiday_music"], ["early_music"], ["sacred_music"], ["gospel"],
  ],
  era: [
    ["renaissance"], ["baroque"], ["classical_era", "c. 1750–1820 (the period, not the genre)"], ["romantic"], ["late_romantic"],
    ["twentieth_century"], ["contemporary", "Living composers / post-1975"],
  ],
  instrumentation: [
    ["orchestra"], ["chamber_orchestra"], ["period_instruments"], ["string_orchestra"], ["brass"],
    ["piano"], ["solo_piano"], ["harpsichord"], ["keyboard"], ["organ"], ["violin"], ["viola"], ["cello"], ["solo_cello"], ["double_bass"],
    ["strings"], ["woodwinds"], ["horn"], ["trumpet"], ["saxophone"], ["alto_saxophone"], ["drums"], ["guitar"], ["harmonica"],
    ["jazz_trio"], ["jazz_quartet"], ["jazz_combo"], ["big_band"], ["hot_five", "Louis Armstrong's Hot Five line-up"], ["rock_band"], ["vocal_group"],
    ["prepared_piano"], ["fortepiano"], ["harp"], ["bass_guitar"], ["clarinet"],
  ],
  voice: [
    ["vocal"], ["choral"], ["choir"], ["a_cappella"], ["soloists", "Vocal soloists with orchestra"],
    ["soprano"], ["mezzo_soprano"], ["alto"], ["contralto"], ["tenor"], ["baritone"], ["bass_voice"], ["bass_baritone"],
    ["male_voice"], ["female_voice"], ["vocal_jazz"], ["countertenor"], ["treble", "Boy soprano"],
  ],
  performance: [
    ["live"], ["studio"], ["historical_recording", "Pre-1950 recording"], ["mono"], ["stereo"], ["remastered"],
    ["cover", "Performance by someone other than the original artist"], ["arrangement", "The work is performed in an arrangement"],
    ["transcription"], ["excerpt", "Not the complete work"], ["incomplete", "Recording is missing parts present in the work"],
    ["complete", "Complete recording of the work"], ["single_track", "Whole work on one track (not split by movement)"],
    ["hip", "Historically informed performance"], ["instrumental_version", "Vocal piece performed without voices"],
    ["vocalese", "Jazz vocal arrangement of an instrumental work"], ["reference_recording", "The recording to reach for"],
    ["original_recording", "The first/definitive recording by the original artist"], ["compilation"], ["box_set"], ["reissue"],
    ["applause"], ["spoken_intro", "Someone talking before the music"], ["intermission"], ["tuning"], ["narration"], ["encore"],
    ["boundary_estimated", "The start of this span is a guess, not a marked cut point"], ["attacca", "Runs straight into the next span without a pause"],
  ],
  theme: [
    ["sacred"], ["liturgical"], ["secular"], ["christmas"], ["advent"], ["lutheran"], ["catholic"], ["death", "Mourning, funeral, requiem themes"],
    ["love_song"], ["political"], ["humor"], ["nature"], ["winter"], ["mythology"], ["biblical"], ["nativity"],
  ],
  role: [
    ["composer"], ["performer"], ["pianist"], ["cellist"], ["violinist"], ["organist"], ["conductor"], ["singer"], ["trumpeter"], ["saxophonist"],
    ["bandleader"], ["songwriter"], ["lyricist"], ["poet"], ["instrumentalist"], ["keyboardist"], ["librettist"], ["arranger"], ["drummer"], ["bassist"], ["guitarist"], ["harmonica_player"],
    ["symphony_orchestra"], ["period_group"], ["chamber_group"], ["choir_group", "The group is a choir"], ["jazz_group"], ["band"], ["duo"],
  ],
  meta: [
    ["needs_review", "Metadata should be checked by a human"], ["itunes_import", "Node created from the iTunes export"],
    ["missing_tracks", "Some tracks of this recording are absent from the library"], ["title_mismatch", "Source track title disagrees with the comp title"],
    ["demo_sample", "Part of the hand-curated demonstration sample"],
  ],
};

export const ALIASES: [alias: string, canonical: string][] = [
  ["sinfonie", "symphony"], ["symphonie", "symphony"], ["quartett", "string_quartet"], ["streichquartett", "string_quartet"],
  ["piano_solo", "solo_piano"], ["harpsichord_work", "keyboard_work"], ["messe", "mass"], ["missa", "mass"], ["totenmesse", "requiem"],
  ["standard", "jazz_standard"], ["dixieland", "trad_jazz"], ["xmas", "christmas"], ["christmas_carol", "carol"],
  ["lieder", "lied"], ["art_songs", "art_song"], ["negro_spiritual", "spiritual"], ["orchestral", "orchestra"],
  ["hot_5", "hot_five"], ["ost", "soundtrack"], ["film_music", "film_score"], ["hist", "historical_recording"],
  ["needs_check", "needs_review"],
];

/** `[antecedent, consequent]` — both may carry `=value`. */
export const IMPLICATIONS: [string, string][] = [
  // -- form → instrumentation / genre
  ["symphony", "orchestra"], ["symphony", "classical"],
  ["concerto", "orchestra"], ["concerto", "classical"],
  ["piano_concerto", "concerto"], ["piano_concerto", "piano"],
  ["violin_concerto", "concerto"], ["violin_concerto", "violin"],
  ["piano_sonata", "sonata"], ["piano_sonata", "solo_piano"], ["sonata", "classical"],
  ["string_quartet", "quartet"], ["string_quartet", "chamber_music"], ["string_quartet", "strings"],
  ["string_quartet", "violin"], ["string_quartet", "viola"], ["string_quartet", "cello"],
  ["chamber_music", "classical"], ["trio", "chamber_music"],
  ["variations", "classical"], ["dance_suite", "suite"], ["suite", "classical"],
  ["opera", "vocal"], ["opera", "orchestra"], ["opera", "classical"], ["music_drama", "opera"],
  ["oratorio", "vocal"], ["oratorio", "choral"], ["oratorio", "orchestra"], ["oratorio", "classical"], ["oratorio", "sacred"],
  ["mass", "choral"], ["mass", "sacred"], ["mass", "liturgical"], ["mass", "classical"], ["requiem", "mass"], ["requiem", "death"],
  ["cantata", "vocal"], ["cantata", "classical"], ["motet", "choral"], ["motet", "sacred"], ["motet", "classical"], ["passion", "oratorio"],
  ["song_cycle", "vocal"], ["song_cycle", "classical"], ["lied", "art_song"], ["art_song", "song"], ["art_song", "vocal"], ["art_song", "classical"],
  ["organ_work", "organ"], ["organ_work", "classical"], ["keyboard_work", "keyboard"], ["keyboard_work", "classical"],
  ["chorale_prelude", "organ_work"], ["chorale_prelude", "chorale"], ["ballet", "orchestra"], ["ballet", "classical"],
  ["film_score", "soundtrack"], ["main_theme", "soundtrack"],
  ["jazz_standard", "song"], ["jazz_standard", "jazz"], ["popular_song", "song"], ["popular_song", "pop"], ["rock_song", "song"], ["rock_song", "rock"],
  ["folk_song", "song"], ["folk_song", "folk"], ["protest_song", "song"], ["protest_song", "political"],
  ["spiritual", "song"], ["spiritual", "sacred"], ["spiritual", "sacred_music"], ["hymn", "song"], ["hymn", "sacred"], ["carol", "song"], ["carol", "christmas"],
  ["blues", "jazz"], ["comic_song", "song"], ["comic_song", "humor"], ["show_tune", "song"], ["show_tune", "pop"],
  // -- parts
  ["aria", "vocal_number"], ["aria", "vocal"], ["arioso", "vocal_number"], ["arioso", "vocal"], ["recitative", "vocal_number"], ["recitative", "vocal"],
  ["accompagnato", "recitative"], ["duet", "vocal_number"], ["duet", "vocal"], ["chorus_number", "vocal_number"], ["chorus_number", "choral"],
  ["sinfonia", "vocal_number"], ["pastorale", "vocal_number"], ["variation", "movement"], ["theme_statement", "movement"],
  ["scherzo", "movement"], ["adagio", "movement"], ["finale", "movement"], ["funeral_march", "march"], ["march", "movement"], ["rondo", "movement"], ["minuet", "movement"],
  ["allemande", "movement"], ["courante", "movement"], ["sarabande", "movement"], ["gigue", "movement"], ["bourree", "movement"], ["gavotte", "movement"], ["prelude", "movement"],
  ["kyrie", "movement"], ["gloria", "movement"], ["credo", "movement"], ["sanctus", "movement"], ["benedictus", "movement"], ["agnus_dei", "movement"],
  ["dies_irae", "movement"], ["offertorium", "movement"], ["lux_aeterna", "movement"], ["libera_me", "movement"],
  ["kyrie", "liturgical"], ["gloria", "liturgical"], ["credo", "liturgical"], ["sanctus", "liturgical"], ["benedictus", "liturgical"], ["agnus_dei", "liturgical"],
  ["ludus", "movement"], ["silentium", "movement"], ["double_concerto", "concerto"], ["chorale_fantasia", "chorale"], ["chorale_fantasia", "choral"],
  // -- genre / era
  ["trad_jazz", "jazz"], ["bebop", "jazz"], ["swing", "jazz"], ["cool_jazz", "jazz"], ["vocal_jazz", "jazz"], ["vocal_jazz", "vocal"],
  ["renaissance", "classical"], ["renaissance", "early_music"], ["baroque", "classical"], ["baroque", "early_music"],
  ["classical_era", "classical"], ["romantic", "classical"], ["late_romantic", "romantic"], ["twentieth_century", "classical"], ["contemporary", "classical"],
  ["holiday_music", "pop"], ["gospel", "sacred_music"], ["christmas", "holiday_music"], ["advent", "christmas"], ["nativity", "christmas"], ["nativity", "biblical"],
  ["sacred_music", "sacred"], ["liturgical", "sacred"], ["lutheran", "sacred"], ["catholic", "sacred"], ["biblical", "sacred"],
  // -- instrumentation
  ["solo_piano", "piano"], ["solo_cello", "cello"], ["piano", "keyboard"], ["harpsichord", "keyboard"], ["organ", "keyboard"],
  ["violin", "strings"], ["viola", "strings"], ["cello", "strings"], ["double_bass", "strings"], ["horn", "brass"], ["trumpet", "brass"],
  ["alto_saxophone", "saxophone"], ["saxophone", "woodwinds"], ["chamber_orchestra", "orchestra"], ["string_orchestra", "orchestra"], ["string_orchestra", "strings"],
  ["jazz_trio", "jazz_combo"], ["jazz_trio", "trio"], ["jazz_quartet", "jazz_combo"], ["jazz_quartet", "quartet"], ["jazz_combo", "jazz"], ["big_band", "jazz"],
  ["hot_five", "jazz_combo"], ["hot_five", "trad_jazz"], ["rock_band", "rock"], ["prepared_piano", "piano"], ["fortepiano", "keyboard"], ["fortepiano", "period_instruments"], ["bass_guitar", "guitar"], ["clarinet", "woodwinds"],
  // -- voice
  ["choral", "vocal"], ["choir", "choral"], ["a_cappella", "vocal"], ["soloists", "vocal"],
  ["soprano", "female_voice"], ["mezzo_soprano", "female_voice"], ["alto", "female_voice"], ["contralto", "female_voice"],
  ["tenor", "male_voice"], ["countertenor", "male_voice"], ["treble", "vocal"], ["baritone", "male_voice"], ["bass_voice", "male_voice"], ["bass_baritone", "male_voice"], ["male_voice", "vocal"], ["female_voice", "vocal"],
  // -- performance
  ["historical_recording", "mono"], ["hip", "period_instruments"], ["vocalese", "arrangement"], ["vocalese", "vocal_jazz"], ["transcription", "arrangement"],
  ["instrumental_version", "arrangement"], ["box_set", "compilation"],
  // -- roles
  ["pianist", "instrumentalist"], ["cellist", "instrumentalist"], ["violinist", "instrumentalist"], ["organist", "instrumentalist"], ["keyboardist", "instrumentalist"],
  ["trumpeter", "instrumentalist"], ["saxophonist", "instrumentalist"], ["instrumentalist", "performer"], ["conductor", "performer"], ["singer", "performer"],
  ["bandleader", "performer"], ["songwriter", "composer"], ["lyricist", "poet"], ["drummer", "instrumentalist"], ["bassist", "instrumentalist"], ["guitarist", "instrumentalist"], ["harmonica_player", "instrumentalist"],
  ["symphony_orchestra", "orchestra"], ["period_group", "period_instruments"], ["choir_group", "choir"], ["jazz_group", "jazz"], ["band", "performer"], ["duo", "performer"],
];

/** Link types: name, allowed from-kinds, allowed to-kinds, description, inverse reading. Not enforced by the database yet. */
export const LINK_TYPES: [string, NodeKind[], NodeKind[], string, string][] = [
  ["composed_by", ["comp"], ["person", "group"], "Wrote the music", "composed"],
  ["words_by", ["comp"], ["person", "group"], "Wrote the words: poet, librettist, lyricist (say which in the label)", "wrote the words of"],
  ["arranged_by", ["comp", "rec"], ["person", "group"], "Arranged or orchestrated; on a rec, for that performance", "arranged"],
  ["completed_by", ["comp"], ["person"], "Completed an unfinished work", "completed"],
  ["dedicated_to", ["comp"], ["person", "group"], "Dedicatee", "dedicatee of"],
  ["arrangement_of", ["comp", "rec"], ["comp"], "This is an arrangement, transcription or excerpt of that comp", "arranged as"],
  ["performed_by", ["rec", "span"], ["person", "group"], "Plays on the recording; label = instrument or role", "performed"],
  ["soloist", ["rec", "span"], ["person"], "Featured soloist; label = instrument", "soloist on"],
  ["sung_by", ["rec", "span"], ["person", "group"], "Vocalist; label = voice type and/or character", "sang"],
  ["conducted_by", ["rec", "span"], ["person"], "", "conducted"],
  ["led_by", ["rec", "span"], ["person"], "Bandleader or director", "led"],
  ["narrated_by", ["rec", "span"], ["person"], "", "narrated"],
  ["member_of", ["person"], ["group"], "Label = instrument and/or years", "has member"],
  ["same_performance_as", ["media"], ["media"], "Two files of one performance (reissue, compilation)", "same performance as"],
];

/** Property keys and their value types. Not enforced by the database yet; search uses them to decide numeric comparison. */
export const PROPERTY_DEFS: [key: string, valueType: ValueType, description: string][] = [
  ["key", "text", "Key of the piece, e.g. 'E minor'"],
  ["itunes_id", "text", "iTunes Persistent ID of a file, for provenance"],
  ["opus", "text", "Opus number"],
  ["catalog", "text", "Thematic catalog number, e.g. 'BWV 988'"],
  ["number", "integer", "Number within a series (Symphony No. 5)"],
  ["nickname", "text", "Popular nickname ('Emperor')"],
  ["composed", "integer", "Year (or year range start) of composition"],
  ["premiered", "integer", "Year of first performance"],
  ["recorded", "integer", "Year recorded"],
  ["released", "integer", "Year of release"],
  ["label", "text", "Record label"],
  ["language", "text", "Language of the text"],
  ["text_by", "text", "Author of the text, when not a credited person"],
  ["text_source", "text", "Bible, liturgy, poet…"],
  ["venue", "text", "Recording venue"],
  ["duration_note", "text", "e.g. 'c. 26 min'"],
  ["tempo", "text", "Tempo marking"],
  ["born", "integer", "Birth year"],
  ["died", "integer", "Death year"],
  ["nationality", "text", ""],
  ["founded", "integer", "Year a group was founded"],
  ["based_in", "text", "City of a group"],
  ["dedicatee", "text", ""],
  ["written_for", "text", "Occasion or commission"],
  ["film", "text", "Film title for soundtrack material"],
  ["character", "text", "Character singing this number"],
  ["meter", "text", "Time signature, e.g. 5/4"],
  ["arranged_by", "text", "Arranger when not a credited person"],
  ["chart_peak", "integer", "Peak chart position"],

  ];

export function seedVocabulary(db: AmusicDb) {
  db.transaction(() => {
    for (const [category, defs] of Object.entries(TAGS)) {
      for (const [name, desc] of defs) db.createTag({ handle: name, category, description: desc });
    }
    for (const [alias, canonical] of ALIASES) db.addHandle(db.requireTag(canonical).id, alias);
    for (const [a, c] of IMPLICATIONS) db.addImplication(a, c);
    // LINK_TYPES and PROPERTY_DEFS are documentation for now; they will become the global schema configuration.
  });
}
