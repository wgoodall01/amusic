/**
 * The tag vocabulary: categories, tags, aliases, implications.
 *
 * This is the curated part of the system. Tagging a node with a name that
 * isn't here throws, exactly so that the vocabulary stays deliberate: a tag
 * system rots when anyone can mint tags casually.
 *
 * Categories are namespaces for humans and UIs; implications carry the
 * semantics. A tag with `value_type` other than "none" must always be
 * written `name=value`.
 */
import type { AmusicDb, ValueType } from "../db/db.ts";

type TagDef = [name: string, description?: string, valueType?: ValueType];

export const CATEGORIES: [name: string, description: string][] = [
  ["form", "What kind of piece it is: symphony, aria, jazz standard, movement…"],
  ["genre", "Broad tradition: classical, jazz, pop, folk…"],
  ["era", "Historical period of the composition"],
  ["instrumentation", "Forces required or used: orchestra, solo piano, string quartet…"],
  ["voice", "Voice types and vocal forces"],
  ["attribute", "Valued facts: key, opus, catalog number, dates, language, label"],
  ["performance", "Facts about a particular recording: live, period instruments, cover, incomplete…"],
  ["theme", "Subject matter and occasion: sacred, christmas, love song, political…"],
  ["role", "What a person or ensemble does: composer, pianist, conductor, orchestra…"],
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
  attribute: [
    ["key", "Key of the piece, e.g. 'E minor'", "text"], ["tonic", "Derived from key", "text"], ["mode", "major / minor / modal", "text"],
    ["opus", "Opus number", "text"], ["catalog", "Thematic catalog number, e.g. 'BWV 988'", "text"], ["number", "Number within a series (Symphony No. 5)", "integer"],
    ["nickname", "Popular nickname ('Emperor')", "text"],
    ["composed", "Year (or year range start) of composition", "integer"], ["premiered", "Year of first performance", "integer"],
    ["recorded", "Year recorded", "integer"], ["released", "Year of release", "integer"], ["label", "Record label", "text"],
    ["language", "Language of the text", "text"], ["text_by", "Author of the text, when not a credited person", "text"],
    ["text_source", "Bible, liturgy, poet…", "text"], ["venue", "Recording venue", "text"], ["duration_note", "e.g. 'c. 26 min'", "text"],
    ["tempo", "Tempo marking", "text"], ["born", "Birth year", "integer"], ["died", "Death year", "integer"], ["nationality", "", "text"],
    ["founded", "Year an ensemble was founded", "integer"], ["based_in", "City of an ensemble", "text"],
    ["dedicatee", "", "text"], ["written_for", "Occasion or commission", "text"], ["film", "Film title for soundtrack material", "text"],
    ["character", "Character singing this number", "text"], ["meter", "Time signature, e.g. 5/4", "text"], ["arranged_by", "Arranger when not a credited person", "text"], ["chart_peak", "Peak chart position", "integer"],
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
    ["symphony_orchestra"], ["period_ensemble"], ["chamber_ensemble"], ["choir_ensemble", "The ensemble is a choir"], ["jazz_group"], ["band"], ["duo"],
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
  ["needs_check", "needs_review"], ["opus_number", "opus"], ["tonality", "key"],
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
  ["symphony_orchestra", "orchestra"], ["period_ensemble", "period_instruments"], ["choir_ensemble", "choir"], ["jazz_group", "jazz"], ["band", "performer"], ["duo", "performer"],
  // -- valued implications: key → tonic + mode (the graph-database part)
  ...keyImplications(),
];

function keyImplications(): [string, string][] {
  const tonics = ["C", "C sharp", "D flat", "D", "E flat", "E", "F", "F sharp", "G", "A flat", "A", "B flat", "B"];
  const out: [string, string][] = [];
  for (const t of tonics) {
    for (const mode of ["major", "minor"]) {
      out.push([`key=${t} ${mode}`, `tonic=${t}`]);
      out.push([`key=${t} ${mode}`, `mode=${mode}`]);
    }
  }
  return out;
}

export const ROLES: [name: string, appliesTo: "comp" | "rec" | "release" | "any", description: string][] = [
  ["composer", "comp", "Wrote the music"],
  ["lyricist", "comp", "Wrote the words of a song"],
  ["librettist", "comp", "Wrote the libretto"],
  ["poet", "comp", "Author of a pre-existing text that was set"],
  ["arranger", "any", "Arranged/orchestrated (on a comp: the arrangement is the comp; on a rec: arranged for this performance)"],
  ["completer", "comp", "Completed an unfinished work"],
  ["performer", "rec", "Generic performer; `detail` names the instrument"],
  ["soloist", "rec", "Featured soloist; `detail` names the instrument"],
  ["singer", "rec", "Vocalist; `detail` names voice type and/or character"],
  ["conductor", "rec", ""],
  ["ensemble", "rec", "Orchestra, choir, band, quartet…"],
  ["leader", "rec", "Bandleader / director of a group"],
  ["narrator", "rec", ""],
  ["producer", "any", ""],
  ["label", "release", ""],
];

export function seedVocabulary(db: AmusicDb) {
  db.transaction(() => {
    CATEGORIES.forEach(([name, desc], i) => db.ensureTagCategory(name, desc, i));
    for (const [category, defs] of Object.entries(TAGS)) {
      for (const [name, desc, vt] of defs) db.ensureTag(name, category, vt ?? "none", desc);
    }
    for (const [alias, canonical] of ALIASES) db.addTagAlias(alias, canonical);
    for (const [a, c] of IMPLICATIONS) db.addImplication(a, c);
    for (const [name, appliesTo, desc] of ROLES) db.ensureRole(name, appliesTo, desc);
  });
}
