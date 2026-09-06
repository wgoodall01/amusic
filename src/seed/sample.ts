/**
 * Hand-curated demonstration sample: ~27 works across symphonic, chamber,
 * keyboard, sacred choral, opera, song, jazz, pop, rock, folk, cabaret,
 * holiday and film music, chosen from the iTunes export to exercise:
 *
 *   - works with several recordings (Kreisleriana ×3, Emperor Concerto ×2 ...)
 *   - deep hierarchy (Ring › Walküre › Act › Scene › number; Mahler 5 parts)
 *   - recordings split differently from the score (Verdi: one track for four
 *     sections; Messiah: one track for two numbers; Tabula Rasa unsplit)
 *   - incomplete recordings (Winterreise missing Gute Nacht)
 *   - excerpts and arrangements (Goldberg Aria in a film score; Swingle
 *     Singers' vocalese of a Bach chorale)
 *   - the same person in different roles (Schnittke composer/performer,
 *     Wagner composer/librettist, Bernstein composer/conductor)
 *   - traditional material with no composer
 *   - a tag vocabulary with implications and valued tags (key ⇒ tonic, mode)
 *
 * Track numbers are iTunes "Track ID"s from the export; the builder resolves
 * them to persistent IDs, audio metadata and releases.
 */
import { ids, type SampleSpec, type CompSpec } from "./types.ts";

const mvts = (titles: (string | [string, string[]])[]): CompSpec[] =>
  titles.map((t) => (typeof t === "string" ? { title: t, tags: ["movement"] } : { title: t[0], tags: ["movement", ...t[1]] }));

export const SAMPLE: SampleSpec = {
  people: {
    // composers
    bach: { name: "Johann Sebastian Bach", sort: "Bach, Johann Sebastian", tags: ["composer", "organist", "born=1685", "died=1750", "nationality=German", "baroque"], aliases: ["J. S. Bach", "Bach"] },
    handel: { name: "George Frideric Handel", sort: "Handel, George Frideric", tags: ["composer", "born=1685", "died=1759", "nationality=German", "baroque"], aliases: ["Georg Friedrich Händel", "Handel"] },
    palestrina: { name: "Giovanni Pierluigi da Palestrina", sort: "Palestrina, Giovanni Pierluigi da", tags: ["composer", "born=1525", "died=1594", "nationality=Italian", "renaissance"], aliases: ["Palestrina"] },
    haydn: { name: "Joseph Haydn", sort: "Haydn, Joseph", tags: ["composer", "born=1732", "died=1809", "nationality=Austrian", "classical_era"], aliases: ["Franz Joseph Haydn", "Haydn"] },
    beethoven: { name: "Ludwig van Beethoven", sort: "Beethoven, Ludwig van", tags: ["composer", "pianist", "born=1770", "died=1827", "nationality=German", "classical_era"], aliases: ["Beethoven"] },
    schubert: { name: "Franz Schubert", sort: "Schubert, Franz", tags: ["composer", "born=1797", "died=1828", "nationality=Austrian", "romantic"], aliases: ["Schubert"] },
    schumann: { name: "Robert Schumann", sort: "Schumann, Robert", tags: ["composer", "born=1810", "died=1856", "nationality=German", "romantic"], aliases: ["Schumann"] },
    wagner: { name: "Richard Wagner", sort: "Wagner, Richard", tags: ["composer", "librettist", "conductor", "born=1813", "died=1883", "nationality=German", "romantic"], aliases: ["Wagner"] },
    brahms: { name: "Johannes Brahms", sort: "Brahms, Johannes", tags: ["composer", "pianist", "born=1833", "died=1897", "nationality=German", "romantic"], aliases: ["Brahms"] },
    verdi: { name: "Giuseppe Verdi", sort: "Verdi, Giuseppe", tags: ["composer", "born=1813", "died=1901", "nationality=Italian", "romantic"], aliases: ["Verdi"] },
    mahler: { name: "Gustav Mahler", sort: "Mahler, Gustav", tags: ["composer", "conductor", "born=1860", "died=1911", "nationality=Austrian", "late_romantic"], aliases: ["Mahler"] },
    shostakovich: { name: "Dmitri Shostakovich", sort: "Shostakovich, Dmitri", tags: ["composer", "pianist", "born=1906", "died=1975", "nationality=Russian", "twentieth_century"], aliases: ["Shostakovich", "Dmitri Schostakowitsch"] },
    messiaen: { name: "Olivier Messiaen", sort: "Messiaen, Olivier", tags: ["composer", "organist", "born=1908", "died=1992", "nationality=French", "twentieth_century"], aliases: ["Messiaen"] },
    part: { name: "Arvo Pärt", sort: "Pärt, Arvo", tags: ["composer", "born=1935", "nationality=Estonian", "contemporary"], aliases: ["Pärt", "Arvo Part"] },
    schnittke: { name: "Alfred Schnittke", sort: "Schnittke, Alfred", tags: ["composer", "pianist", "born=1934", "died=1998", "nationality=Russian", "twentieth_century"], description: "Appears here as a performer (prepared piano in Tabula Rasa), not as a composer." },
    porter: { name: "Cole Porter", sort: "Porter, Cole", tags: ["songwriter", "lyricist", "born=1891", "died=1964", "nationality=American"] },
    lennon: { name: "John Lennon", sort: "Lennon, John", tags: ["songwriter", "singer", "guitarist", "born=1940", "died=1980", "nationality=British"] },
    mccartney: { name: "Paul McCartney", sort: "McCartney, Paul", tags: ["songwriter", "singer", "bassist", "born=1942", "nationality=British"] },
    harrison: { name: "George Harrison", sort: "Harrison, George", tags: ["songwriter", "guitarist", "born=1943", "died=2001", "nationality=British"] },
    starr: { name: "Ringo Starr", sort: "Starr, Ringo", tags: ["drummer", "born=1940", "nationality=British"] },
    desmond: { name: "Paul Desmond", sort: "Desmond, Paul", tags: ["composer", "saxophonist", "born=1924", "died=1977", "nationality=American"] },
    oliver: { name: "Joe \"King\" Oliver", sort: "Oliver, Joe", tags: ["composer", "trumpeter", "bandleader", "born=1885", "died=1938", "nationality=American"], aliases: ["King Oliver"] },
    cwilliams: { name: "Clarence Williams", sort: "Williams, Clarence", tags: ["composer", "lyricist", "pianist", "born=1893", "died=1965", "nationality=American"] },
    berlin: { name: "Irving Berlin", sort: "Berlin, Irving", tags: ["songwriter", "lyricist", "born=1888", "died=1989", "nationality=American"] },
    flanders: { name: "Michael Flanders", sort: "Flanders, Michael", tags: ["lyricist", "singer", "born=1922", "died=1975", "nationality=British"] },
    swann: { name: "Donald Swann", sort: "Swann, Donald", tags: ["composer", "pianist", "born=1923", "died=1994", "nationality=British"] },
    dylan: { name: "Bob Dylan", sort: "Dylan, Bob", tags: ["songwriter", "singer", "guitarist", "harmonica_player", "born=1941", "nationality=American"] },
    townshend: { name: "Pete Townshend", sort: "Townshend, Pete", tags: ["songwriter", "guitarist", "singer", "born=1945", "nationality=British"] },
    yared: { name: "Gabriel Yared", sort: "Yared, Gabriel", tags: ["composer", "born=1949", "nationality=French"] },
    // text authors
    muller: { name: "Wilhelm Müller", sort: "Müller, Wilhelm", tags: ["poet", "born=1794", "died=1827", "nationality=German"] },
    jennens: { name: "Charles Jennens", sort: "Jennens, Charles", tags: ["librettist", "born=1700", "died=1773", "nationality=British"] },
    nicolai: { name: "Philipp Nicolai", sort: "Nicolai, Philipp", tags: ["poet", "born=1556", "died=1608", "nationality=German"], description: "Lutheran pastor; wrote the chorale 'Wachet auf, ruft uns die Stimme' (1599)." },
    // performers
    gould: { name: "Glenn Gould", sort: "Gould, Glenn", tags: ["pianist", "born=1932", "died=1982", "nationality=Canadian"] },
    casals: { name: "Pablo Casals", sort: "Casals, Pablo", tags: ["cellist", "conductor", "composer", "born=1876", "died=1973", "nationality=Spanish"], aliases: ["Pau Casals"] },
    dupre: { name: "Jacqueline du Pré", sort: "du Pré, Jacqueline", tags: ["cellist", "born=1945", "died=1987", "nationality=British"], aliases: ["Jacqueline Du Pre"] },
    steinberg: { name: "Julie Steinberg", sort: "Steinberg, Julie", tags: ["pianist", "nationality=American"] },
    gardiner: { name: "John Eliot Gardiner", sort: "Gardiner, John Eliot", tags: ["conductor", "born=1943", "nationality=British"], aliases: ["Sir John Eliot Gardiner"] },
    christophers: { name: "Harry Christophers", sort: "Christophers, Harry", tags: ["conductor", "born=1953", "nationality=British"] },
    phillips: { name: "Peter Phillips", sort: "Phillips, Peter", tags: ["conductor", "born=1953", "nationality=British"], aliases: ["Peter Philips"] },
    brendel: { name: "Alfred Brendel", sort: "Brendel, Alfred", tags: ["pianist", "born=1931", "died=2025", "nationality=Austrian"] },
    ashkenazy: { name: "Vladimir Ashkenazy", sort: "Ashkenazy, Vladimir", tags: ["pianist", "conductor", "born=1937", "nationality=Russian"] },
    solti: { name: "Georg Solti", sort: "Solti, Georg", tags: ["conductor", "born=1912", "died=1997", "nationality=Hungarian"], aliases: ["Sir Georg Solti"] },
    tan: { name: "Melvyn Tan", sort: "Tan, Melvyn", tags: ["pianist", "born=1956", "nationality=Singaporean"], description: "Fortepiano specialist." },
    norrington: { name: "Roger Norrington", sort: "Norrington, Roger", tags: ["conductor", "born=1934", "died=2025", "nationality=British"], aliases: ["Sir Roger Norrington"] },
    fischer_dieskau: { name: "Dietrich Fischer-Dieskau", sort: "Fischer-Dieskau, Dietrich", tags: ["singer", "baritone", "conductor", "born=1925", "died=2012", "nationality=German"] },
    moore: { name: "Gerald Moore", sort: "Moore, Gerald", tags: ["pianist", "born=1899", "died=1987", "nationality=British"] },
    horowitz: { name: "Vladimir Horowitz", sort: "Horowitz, Vladimir", tags: ["pianist", "born=1903", "died=1989", "nationality=American"] },
    argerich: { name: "Martha Argerich", sort: "Argerich, Martha", tags: ["pianist", "born=1941", "nationality=Argentine"] },
    karajan: { name: "Herbert von Karajan", sort: "Karajan, Herbert von", tags: ["conductor", "born=1908", "died=1989", "nationality=Austrian"] },
    rattle: { name: "Simon Rattle", sort: "Rattle, Simon", tags: ["conductor", "born=1955", "nationality=British"], aliases: ["Sir Simon Rattle"] },
    bernstein: { name: "Leonard Bernstein", sort: "Bernstein, Leonard", tags: ["conductor", "composer", "pianist", "born=1918", "died=1990", "nationality=American"] },
    latry: { name: "Olivier Latry", sort: "Latry, Olivier", tags: ["organist", "born=1962", "nationality=French"] },
    kremer: { name: "Gidon Kremer", sort: "Kremer, Gidon", tags: ["violinist", "born=1947", "nationality=Latvian"] },
    grindenko: { name: "Tatjana Grindenko", sort: "Grindenko, Tatjana", tags: ["violinist", "born=1946", "nationality=Russian"], aliases: ["Tatiana Gridenko"] },
    sondeckis: { name: "Saulius Sondeckis", sort: "Sondeckis, Saulius", tags: ["conductor", "born=1928", "died=2016", "nationality=Lithuanian"] },
    dubeau: { name: "Angèle Dubeau", sort: "Dubeau, Angèle", tags: ["violinist", "born=1962", "nationality=Canadian"] },
    peterson: { name: "Oscar Peterson", sort: "Peterson, Oscar", tags: ["pianist", "bandleader", "composer", "born=1925", "died=2007", "nationality=Canadian"] },
    rbrown: { name: "Ray Brown", sort: "Brown, Ray", tags: ["bassist", "born=1926", "died=2002", "nationality=American"] },
    thigpen: { name: "Ed Thigpen", sort: "Thigpen, Ed", tags: ["drummer", "born=1930", "died=2010", "nationality=American"] },
    ogerman: { name: "Claus Ogerman", sort: "Ogerman, Claus", tags: ["arranger", "conductor", "composer", "born=1930", "died=2016", "nationality=German"] },
    brubeck: { name: "Dave Brubeck", sort: "Brubeck, Dave", tags: ["pianist", "composer", "bandleader", "born=1920", "died=2012", "nationality=American"] },
    morello: { name: "Joe Morello", sort: "Morello, Joe", tags: ["drummer", "born=1928", "died=2011", "nationality=American"] },
    wright: { name: "Eugene Wright", sort: "Wright, Eugene", tags: ["bassist", "born=1923", "died=2020", "nationality=American"] },
    armstrong: { name: "Louis Armstrong", sort: "Armstrong, Louis", tags: ["trumpeter", "singer", "bandleader", "born=1901", "died=1971", "nationality=American"], aliases: ["Satchmo", "Pops"] },
    hines: { name: "Earl Hines", sort: "Hines, Earl", tags: ["pianist", "bandleader", "born=1903", "died=1983", "nationality=American"], aliases: ["Earl \"Fatha\" Hines"] },
    sy_oliver: { name: "Sy Oliver", sort: "Oliver, Sy", tags: ["arranger", "conductor", "trumpeter", "born=1910", "died=1988", "nationality=American"] },
    crosby: { name: "Bing Crosby", sort: "Crosby, Bing", tags: ["singer", "born=1903", "died=1977", "nationality=American"] },
    sinatra: { name: "Frank Sinatra", sort: "Sinatra, Frank", tags: ["singer", "born=1915", "died=1998", "nationality=American"] },
    jenkins: { name: "Gordon Jenkins", sort: "Jenkins, Gordon", tags: ["arranger", "conductor", "born=1910", "died=1984", "nationality=American"] },
    parker: { name: "Charlie Parker", sort: "Parker, Charlie", tags: ["saxophonist", "composer", "born=1920", "died=1955", "nationality=American"], aliases: ["Bird", "Charlie \"Bird\" Parker"] },
    daltrey: { name: "Roger Daltrey", sort: "Daltrey, Roger", tags: ["singer", "born=1944", "nationality=British"] },
    entwistle: { name: "John Entwistle", sort: "Entwistle, John", tags: ["bassist", "born=1944", "died=2002", "nationality=British"] },
    moon: { name: "Keith Moon", sort: "Moon, Keith", tags: ["drummer", "born=1946", "died=1978", "nationality=British"] },
    yarrow: { name: "Peter Yarrow", sort: "Yarrow, Peter", tags: ["singer", "guitarist", "born=1938", "died=2025", "nationality=American"] },
    stookey: { name: "Noel Paul Stookey", sort: "Stookey, Noel Paul", tags: ["singer", "guitarist", "born=1937", "nationality=American"] },
    travers: { name: "Mary Travers", sort: "Travers, Mary", tags: ["singer", "born=1936", "died=2009", "nationality=American"] },
    ward_swingle: { name: "Ward Swingle", sort: "Swingle, Ward", tags: ["arranger", "conductor", "singer", "born=1927", "died=2015", "nationality=American"] },
    rabinowitz: { name: "Harry Rabinowitz", sort: "Rabinowitz, Harry", tags: ["conductor", "born=1916", "died=2016", "nationality=British"] },
    // singers in the big vocal works
    nilsson: { name: "Birgit Nilsson", sort: "Nilsson, Birgit", tags: ["singer", "soprano", "born=1918", "died=2005", "nationality=Swedish"] },
    hotter: { name: "Hans Hotter", sort: "Hotter, Hans", tags: ["singer", "bass_baritone", "born=1909", "died=2003", "nationality=German"] },
    king: { name: "James King", sort: "King, James", tags: ["singer", "tenor", "born=1925", "died=2005", "nationality=American"] },
    crespin: { name: "Régine Crespin", sort: "Crespin, Régine", tags: ["singer", "soprano", "born=1927", "died=2007", "nationality=French"] },
    frick: { name: "Gottlob Frick", sort: "Frick, Gottlob", tags: ["singer", "bass_voice", "born=1906", "died=1994", "nationality=German"] },
    ludwig: { name: "Christa Ludwig", sort: "Ludwig, Christa", tags: ["singer", "mezzo_soprano", "born=1928", "died=2021", "nationality=German"] },
    freni: { name: "Mirella Freni", sort: "Freni, Mirella", tags: ["singer", "soprano", "born=1935", "died=2020", "nationality=Italian"] },
    cossutta: { name: "Carlo Cossutta", sort: "Cossutta, Carlo", tags: ["singer", "tenor", "born=1932", "died=2000", "nationality=Italian"] },
    ghiaurov: { name: "Nicolai Ghiaurov", sort: "Ghiaurov, Nicolai", tags: ["singer", "bass_voice", "born=1929", "died=2004", "nationality=Bulgarian"] },
    sutherland: { name: "Joan Sutherland", sort: "Sutherland, Joan", tags: ["singer", "soprano", "born=1926", "died=2010", "nationality=Australian"] },
    horne: { name: "Marilyn Horne", sort: "Horne, Marilyn", tags: ["singer", "mezzo_soprano", "born=1934", "nationality=American"] },
    pavarotti: { name: "Luciano Pavarotti", sort: "Pavarotti, Luciano", tags: ["singer", "tenor", "born=1935", "died=2007", "nationality=Italian"] },
    talvela: { name: "Martti Talvela", sort: "Talvela, Martti", tags: ["singer", "bass_voice", "born=1935", "died=1989", "nationality=Finnish"] },
    hendricks: { name: "Barbara Hendricks", sort: "Hendricks, Barbara", tags: ["singer", "soprano", "born=1948", "nationality=American"] },
    van_dam: { name: "José van Dam", sort: "van Dam, José", tags: ["singer", "bass_baritone", "born=1940", "nationality=Belgian"] },
    margiono: { name: "Charlotte Margiono", sort: "Margiono, Charlotte", tags: ["singer", "soprano", "born=1955", "nationality=Dutch"] },
    gilfry: { name: "Rodney Gilfry", sort: "Gilfry, Rodney", tags: ["singer", "baritone", "born=1959", "nationality=American"] },
    marshall: { name: "Margaret Marshall", sort: "Marshall, Margaret", tags: ["singer", "soprano", "born=1949", "nationality=British"] },
    robbin: { name: "Catherine Robbin", sort: "Robbin, Catherine", tags: ["singer", "mezzo_soprano", "born=1950", "nationality=Canadian"] },
    brett: { name: "Charles Brett", sort: "Brett, Charles", tags: ["singer", "countertenor", "born=1941", "nationality=British"] },
    rolfe_johnson: { name: "Anthony Rolfe Johnson", sort: "Rolfe Johnson, Anthony", tags: ["singer", "tenor", "born=1940", "died=2010", "nationality=British"], aliases: ["Anthony Rolfe-Johnson"] },
    hale: { name: "Robert Hale", sort: "Hale, Robert", tags: ["singer", "bass_baritone", "born=1933", "nationality=American"] },
    quirke: { name: "Saul Quirke", sort: "Quirke, Saul", tags: ["singer", "treble"] },
  },

  groups: {
    ebs: { name: "English Baroque Soloists", tags: ["period_group", "orchestra", "founded=1978", "based_in=London"] },
    monteverdi: { name: "Monteverdi Choir", tags: ["choir_group", "founded=1964", "based_in=London"] },
    orr: { name: "Orchestre Révolutionnaire et Romantique", tags: ["period_group", "orchestra", "founded=1989"], aliases: ["Orchestre Revolutionnaire et Romantique"] },
    sixteen: { name: "The Sixteen", tags: ["choir_group", "founded=1979", "based_in=London"] },
    tallis: { name: "The Tallis Scholars", tags: ["choir_group", "founded=1973", "based_in=Oxford"] },
    angeles: { name: "Angeles Quartet", tags: ["chamber_group", "strings", "founded=1988", "based_in=Los Angeles"] },
    rubio: { name: "Rubio Quartet", tags: ["chamber_group", "strings", "founded=1992", "based_in=Antwerp"] },
    cso: { name: "Chicago Symphony Orchestra", tags: ["symphony_orchestra", "founded=1891", "based_in=Chicago"] },
    lcp: { name: "London Classical Players", tags: ["period_group", "orchestra", "founded=1978", "based_in=London"] },
    vpo: { name: "Vienna Philharmonic", sort: "Vienna Philharmonic", tags: ["symphony_orchestra", "founded=1842", "based_in=Vienna"], aliases: ["Wiener Philharmoniker", "VPO"] },
    bpo: { name: "Berlin Philharmonic", tags: ["symphony_orchestra", "founded=1882", "based_in=Berlin"], aliases: ["Berliner Philharmoniker", "BPO"] },
    singverein: { name: "Wiener Singverein", tags: ["choir_group", "founded=1858", "based_in=Vienna"], aliases: ["Vienna Singverein"] },
    vsoc: { name: "Vienna State Opera Chorus", tags: ["choir_group", "based_in=Vienna"], aliases: ["Wiener Staatsopernchor"] },
    lco: { name: "Lithuanian Chamber Orchestra", tags: ["chamber_group", "orchestra", "founded=1960", "based_in=Vilnius"] },
    lapieta: { name: "La Pietà", tags: ["chamber_group", "string_orchestra", "founded=1997", "based_in=Montreal"] },
    asmf: { name: "Academy of St Martin in the Fields", tags: ["chamber_group", "orchestra", "founded=1958", "based_in=London"], aliases: ["Academy Of St. Martin In The Fields"] },
    optrio: { name: "Oscar Peterson Trio", tags: ["jazz_group", "jazz_trio"], members: [["peterson", "piano"], ["rbrown", "bass"], ["thigpen", "drums"]], description: "The 1959–65 line-up." },
    brubeckq: { name: "The Dave Brubeck Quartet", tags: ["jazz_group", "jazz_quartet", "founded=1951"], members: [["brubeck", "piano"], ["desmond", "alto saxophone"], ["morello", "drums"], ["wright", "bass"]] },
    hotfive: { name: "Louis Armstrong and His Hot Five", tags: ["jazz_group", "hot_five", "founded=1925"], members: [["armstrong", "trumpet, vocals"], ["hines", "piano"]] },
    allstars: { name: "Louis Armstrong and His All Stars", tags: ["jazz_group", "jazz_combo", "founded=1947"], members: [["armstrong", "trumpet, vocals"]] },
    syoliverchoir: { name: "Sy Oliver Choir", tags: ["choir_group", "gospel"] },
    trotter: { name: "John Scott Trotter and His Orchestra", tags: ["orchestra", "swing"] },
    beatles: { name: "The Beatles", tags: ["band", "rock_band", "founded=1960", "based_in=Liverpool"], members: [["lennon", "vocals, guitar"], ["mccartney", "vocals, bass"], ["harrison", "guitar"], ["starr", "drums"]] },
    who: { name: "The Who", tags: ["band", "rock_band", "founded=1964", "based_in=London"], members: [["daltrey", "vocals"], ["townshend", "guitar"], ["entwistle", "bass"], ["moon", "drums"]] },
    ppm: { name: "Peter, Paul and Mary", tags: ["band", "vocal_group", "folk", "founded=1961", "based_in=New York"], members: [["yarrow"], ["stookey"], ["travers"]], aliases: ["Peter, Paul & Mary", "Peter, Paul And Mary"] },
    fs: { name: "Flanders and Swann", tags: ["duo", "cabaret", "founded=1956"], members: [["flanders", "vocals"], ["swann", "piano, vocals"]], aliases: ["Flanders & Swann"] },
    swingle: { name: "The Swingle Singers", tags: ["vocal_group", "vocal_jazz", "a_cappella", "founded=1962", "based_in=Paris"], aliases: ["Swingle Singers"] },
  },

  works: [
    // ------------------------------------------------------------------ Bach
    {
      title: "Goldberg Variations",
      tags: ["variations", "keyboard_work", "harpsichord", "baroque", "key=G major", "catalog=BWV 988", "composed=1741", "secular"],
      credits: [{ who: "bach", role: "composer" }],
      aliases: ["Aria mit verschiedenen Veränderungen", "Clavier-Übung IV", "Goldberg-Variationen"],
      description: "Published 1741 as the fourth part of the Clavier-Übung. The iTunes titles misspell the catalog as 'BMV988'.",
      parts: [
        { title: "Aria", tags: ["theme_statement", "sarabande", "key=G major"] },
        ...Array.from({ length: 30 }, (_, i) => {
          const n = i + 1;
          const tags = ["variation"];
          if (n % 3 === 0 && n < 30) tags.push("canon");
          if (n === 15 || n === 21 || n === 25) tags.push("key=G minor");
          if (n === 10) tags.push("fugue");
          const extra = n % 3 === 0 && n < 30 ? ` (Canone alla ${["Unisono", "Seconda", "Terza", "Quarta", "Quinta", "Sesta", "Settima", "Ottava", "Nona"][n / 3 - 1]})` : n === 10 ? " (Fughetta)" : n === 16 ? " (Ouverture)" : n === 30 ? " (Quodlibet)" : "";
          return { title: `Variatio ${n}${extra}`, tags };
        }),
        { title: "Aria da capo", tags: ["theme_statement", "key=G major"] },
      ],
      recs: [
        {
          title: "Glenn Gould, 1981",
          tags: ["piano", "studio", "recorded=1981", "reference_recording", "stereo"],
          credits: [{ who: "gould", role: "performer", detail: "piano" }],
          description: "Gould's second, valedictory Goldberg (CBS, released 1982). iTunes labels the release 1990 — the CD reissue.",
          tracks: [3421, 3423, 3425, 3427, 3429, 3431, 3433, 3435, 3437, 3487, 3489, 3491, 3493, 3495, 3497, 3499, 3501, 3503, 3505, 3553, 3555, 3557, 3559, 3561, 3563, 3565, 3567, 3569, 3571, 3573, 3575, 3577],
        },
        {
          of: ["Aria"],
          title: "Aria, from The English Patient soundtrack",
          tags: ["piano", "excerpt", "soundtrack", "film=The English Patient", "recorded=1996"],
          credits: [{ who: "steinberg", role: "performer", detail: "piano" }],
          whole: [5999],
        },
      ],
    },
    {
      title: "Cello Suite No. 1 in G major",
      tags: ["dance_suite", "solo_cello", "baroque", "key=G major", "catalog=BWV 1007", "number=1", "composed=1720", "secular"],
      credits: [{ who: "bach", role: "composer" }],
      aliases: ["Suite for Violoncello Solo No. 1"],
      parts: [
        { title: "Prélude", tags: ["prelude", "key=G major"] },
        { title: "Allemande", tags: ["allemande"] },
        { title: "Courante", tags: ["courante"] },
        { title: "Sarabande", tags: ["sarabande"] },
        { title: "Menuet I & II", tags: ["minuet"] },
        { title: "Gigue", tags: ["gigue"] },
      ],
      recs: [
        {
          title: "Pablo Casals, 1938",
          tags: ["historical_recording", "studio", "recorded=1938", "reference_recording"],
          credits: [{ who: "casals", role: "performer", detail: "cello" }],
          description: "From the first complete recording of the suites (Paris/London, 1936–39).",
          tracks: [3649, 3653, 3657, 3661, 3665, 3669],
        },
        {
          title: "Jacqueline du Pré, 1962",
          tags: ["mono", "recorded=1962"],
          credits: [{ who: "dupre", role: "performer", detail: "cello" }],
          description: "BBC studio recording, issued decades later.",
          tracks: ids(17029, 6),
        },
      ],
    },
    {
      title: "Wachet auf, ruft uns die Stimme",
      tags: ["cantata", "sacred", "lutheran", "chorale", "choral", "orchestra", "soloists", "baroque", "key=E flat major", "catalog=BWV 140", "composed=1731", "language=German", "written_for=27th Sunday after Trinity"],
      credits: [
        { who: "bach", role: "composer" },
        { who: "nicolai", role: "poet", detail: "chorale text, 1599 (movements 1, 4, 7)" },
      ],
      aliases: ["Cantata BWV 140", "Sleepers, Wake"],
      parts: [
        { title: "Wachet auf, ruft uns die Stimme", tags: ["chorus_number", "chorale_fantasia", "key=E flat major"] },
        { title: "Er kommt, er kommt", tags: ["recitative", "tenor"] },
        { title: "Wenn kömmst du, mein Heil?", tags: ["aria", "duet", "soprano", "bass_voice", "key=C minor"] },
        { title: "Zion hört die Wächter singen", tags: ["chorale", "tenor", "key=E flat major"], aliases: ["Sleepers Awake (chorale)", "Schübler Chorale BWV 645 (organ transcription)"] },
        { title: "So geh herein zu mir", tags: ["recitative", "bass_voice"] },
        { title: "Mein Freund ist mein!", tags: ["aria", "duet", "soprano", "bass_voice", "key=B flat major"] },
        { title: "Gloria sei dir gesungen", tags: ["chorale", "chorus_number", "key=E flat major"] },
      ],
      recs: [
        {
          title: "Gardiner, Bach Cantata Pilgrimage, 2000",
          tags: ["hip", "live", "recorded=2000", "label=Soli Deo Gloria"],
          credits: [
            { who: "gardiner", role: "conductor" },
            { who: "ebs", role: "group" },
            { who: "monteverdi", role: "group" },
          ],
          tracks: ids(23429, 7),
        },
        {
          title: "The Swingle Singers, Bach Hits Back",
          tags: ["vocalese", "a_cappella", "excerpt", "arrangement", "recorded=1991"],
          credits: [
            { who: "swingle", role: "group" },
            { who: "ward_swingle", role: "arranger" },
          ],
          description: "Only movements 4 and 7 are performed; the second track is titled just 'Chorale' in iTunes.",
          tracks: [null, null, null, 17803, null, null, 17805],
        },
      ],
    },
    // ---------------------------------------------------------------- Handel
    {
      title: "Messiah",
      tags: ["oratorio", "baroque", "soloists", "catalog=HWV 56", "composed=1741", "premiered=1742", "language=English", "text_source=Bible (KJV) and Book of Common Prayer", "biblical"],
      credits: [
        { who: "handel", role: "composer" },
        { who: "jennens", role: "librettist" },
      ],
      parts: [
        {
          title: "Part I",
          tags: ["act", "advent", "nativity"],
          parts: messiahNumbers([
            [0, "Sinfony", "sinfonia"], [1, "Comfort ye, my people", "accompagnato", "tenor"], [2, "Ev'ry valley shall be exalted", "aria", "tenor"],
            [3, "And the glory of the Lord", "chorus_number"], [4, "Thus saith the Lord", "accompagnato", "bass_voice"], [5, "But who may abide the day of His coming", "aria", "alto"],
            [6, "And He shall purify", "chorus_number"], [7, "Behold, a virgin shall conceive", "recitative", "alto"], [8, "O thou that tellest good tidings to Zion", "aria", "alto"],
            [9, "O thou that tellest good tidings to Zion", "chorus_number"], [10, "For behold, darkness shall cover the earth", "accompagnato", "bass_voice"], [11, "The people that walked in darkness", "aria", "bass_voice"],
            [12, "For unto us a Child is born", "chorus_number"], [13, "Pifa (Pastoral Symphony)", "pastorale"], [14, "There were shepherds abiding in the field", "recitative", "soprano"],
            [15, "Glory to God in the highest", "chorus_number"], [16, "Rejoice greatly, O daughter of Zion", "aria", "soprano"], [17, "Then shall the eyes of the blind", "recitative", "alto"],
            [18, "He shall feed His flock", "duet", "alto", "soprano"], [19, "His yoke is easy", "chorus_number"],
          ]),
        },
        {
          title: "Part II",
          tags: ["act", "death"],
          parts: messiahNumbers([
            [20, "Behold the Lamb of God", "chorus_number"], [21, "He was despised", "aria", "alto"], [22, "Surely He hath borne our griefs", "chorus_number"],
            [23, "And with His stripes we are healed", "chorus_number"], [24, "All we like sheep have gone astray", "chorus_number"], [25, "All they that see Him", "accompagnato", "tenor"],
            [26, "He trusted in God", "chorus_number"], [27, "Thy rebuke hath broken His heart", "accompagnato", "tenor"], [28, "Behold, and see if there be any sorrow", "arioso", "tenor"],
            [29, "He was cut off", "accompagnato", "tenor"], [30, "But Thou didst not leave His soul in hell", "aria", "tenor"], [31, "Lift up your heads", "chorus_number"],
            [32, "Unto which of the angels", "recitative", "tenor"], [33, "Let all the angels of God", "chorus_number"], [34, "Thou art gone up on high", "aria", "bass_voice"],
            [35, "The Lord gave the word", "chorus_number"], [36, "How beautiful are the feet", "aria", "soprano"], [37, "Their sound is gone out", "chorus_number"],
            [38, "Why do the nations", "aria", "bass_voice"], [39, "Let us break their bonds asunder", "chorus_number"], [40, "He that dwelleth in heaven", "recitative", "tenor"],
            [41, "Thou shalt break them", "aria", "tenor"], [42, "Hallelujah", "chorus_number"],
          ]),
        },
        {
          title: "Part III",
          tags: ["act"],
          parts: messiahNumbers([
            [43, "I know that my Redeemer liveth", "aria", "soprano"], [44, "Since by man came death", "chorus_number"], [45, "Behold, I tell you a mystery", "accompagnato", "bass_voice"],
            [46, "The trumpet shall sound", "aria", "bass_voice", "trumpet"], [47, "Then shall be brought to pass", "recitative", "alto"], [48, "O death, where is thy sting?", "duet", "alto", "tenor"],
            [49, "But thanks be to God", "chorus_number"], [50, "If God be for us", "aria", "soprano"], [51, "Worthy is the Lamb … Amen", "chorus_number", "fugue"],
          ]),
        },
      ],
      recs: [
        {
          title: "Gardiner, 1982",
          tags: ["hip", "studio", "recorded=1982", "label=Philips", "complete"],
          credits: [
            { who: "gardiner", role: "conductor" },
            { who: "ebs", role: "group" },
            { who: "monteverdi", role: "group" },
            { who: "marshall", role: "singer", detail: "soprano" },
            { who: "robbin", role: "singer", detail: "contralto" },
            { who: "brett", role: "singer", detail: "countertenor" },
            { who: "rolfe_johnson", role: "singer", detail: "tenor" },
            { who: "hale", role: "singer", detail: "bass" },
            { who: "quirke", role: "singer", detail: "treble" },
          ],
          description: "Track 9 of disc 1 carries both No. 8 (air) and No. 9 (chorus).",
          tracks: [...ids(18043, 8), { id: 18059, covers: 2 }, ...ids(18061, 42)],
        },
      ],
    },
    // ------------------------------------------------------------ Palestrina
    {
      title: "Missa Papae Marcelli",
      tags: ["mass", "renaissance", "a_cappella", "catholic", "composed=1562", "language=Latin"],
      credits: [{ who: "palestrina", role: "composer" }],
      aliases: ["Pope Marcellus Mass"],
      description: "Six voices (SATTBB). Legend has it the mass persuaded the Council of Trent to keep polyphony.",
      parts: [
        { title: "Kyrie", tags: ["kyrie"] },
        { title: "Gloria", tags: ["gloria"] },
        { title: "Credo", tags: ["credo"] },
        { title: "Sanctus & Benedictus", tags: ["sanctus", "benedictus"] },
        { title: "Agnus Dei I", tags: ["agnus_dei"] },
        { title: "Agnus Dei II", tags: ["agnus_dei", "canon"], description: "Seven voices." },
      ],
      recs: [
        {
          title: "The Sixteen / Christophers",
          tags: ["studio", "label=Coro"],
          credits: [{ who: "christophers", role: "conductor" }, { who: "sixteen", role: "group" }],
          tracks: ids(7629, 6),
        },
        {
          title: "The Tallis Scholars / Phillips, 1980",
          tags: ["studio", "recorded=1980", "label=Gimell", "reference_recording"],
          credits: [{ who: "phillips", role: "conductor" }, { who: "tallis", role: "group" }],
          description: "Both Agnus Dei settings are on one track.",
          tracks: [16989, 16991, 16993, 16995, { id: 16997, covers: 2 }],
        },
      ],
    },
    // ----------------------------------------------------------------- Haydn
    {
      title: "String Quartet in C major, Op. 76 No. 3 \"Emperor\"",
      tags: ["string_quartet", "classical_era", "key=C major", "opus=76/3", "catalog=Hob. III:77", "composed=1797", "nickname=Emperor"],
      credits: [{ who: "haydn", role: "composer" }],
      aliases: ["Kaiserquartett", "Emperor Quartet"],
      parts: [
        { title: "Allegro", tags: ["movement", "key=C major"] },
        { title: "Poco adagio, cantabile", tags: ["movement", "variations", "key=G major"], description: "Variations on 'Gott erhalte Franz den Kaiser'." },
        { title: "Menuetto. Allegro", tags: ["minuet", "key=C major"] },
        { title: "Finale. Presto", tags: ["finale", "key=C minor"] },
      ],
      recs: [
        {
          title: "Angeles Quartet",
          tags: ["studio", "label=Philips"],
          credits: [{ who: "angeles", role: "group" }],
          description: "From the complete Haydn quartets (Philips, 1994–2001).",
          tracks: ids(6467, 4),
        },
      ],
    },
    // ------------------------------------------------------------- Beethoven
    {
      title: "Piano Sonata No. 23 in F minor, Op. 57 \"Appassionata\"",
      tags: ["piano_sonata", "classical_era", "key=F minor", "opus=57", "number=23", "composed=1805", "nickname=Appassionata"],
      credits: [{ who: "beethoven", role: "composer" }],
      parts: [
        { title: "Allegro assai", tags: ["movement", "key=F minor"] },
        { title: "Andante con moto", tags: ["movement", "variations", "key=D flat major"] },
        { title: "Allegro ma non troppo – Presto", tags: ["finale", "key=F minor"] },
      ],
      recs: [
        {
          title: "Alfred Brendel, 1970s",
          tags: ["studio", "recorded=1976", "label=Philips"],
          credits: [{ who: "brendel", role: "performer", detail: "piano" }],
          tracks: ids(4333, 3),
        },
      ],
    },
    {
      title: "Piano Concerto No. 5 in E flat major, Op. 73 \"Emperor\"",
      tags: ["piano_concerto", "classical_era", "key=E flat major", "opus=73", "number=5", "composed=1809", "premiered=1811", "nickname=Emperor"],
      credits: [{ who: "beethoven", role: "composer" }],
      parts: [
        { title: "Allegro", tags: ["movement", "key=E flat major"] },
        { title: "Adagio un poco mosso", tags: ["adagio", "key=B major"] },
        { title: "Rondo. Allegro", tags: ["rondo", "finale", "key=E flat major"] },
      ],
      recs: [
        {
          title: "Ashkenazy / Solti / Chicago, 1972",
          tags: ["studio", "recorded=1972", "label=Decca", "stereo"],
          credits: [
            { who: "ashkenazy", role: "soloist", detail: "piano" },
            { who: "solti", role: "conductor" },
            { who: "cso", role: "group" },
          ],
          tracks: [4133, 4137, 4141],
        },
        {
          title: "Tan / Norrington / London Classical Players, 1989",
          tags: ["hip", "fortepiano", "studio", "recorded=1989", "label=EMI"],
          credits: [
            { who: "tan", role: "soloist", detail: "fortepiano" },
            { who: "norrington", role: "conductor" },
            { who: "lcp", role: "group" },
          ],
          tracks: [4135, 4139, 4143],
        },
      ],
    },
    // -------------------------------------------------------------- Schubert
    {
      title: "Winterreise",
      tags: ["song_cycle", "lied", "romantic", "piano", "catalog=D 911", "opus=89", "composed=1827", "language=German", "winter", "death"],
      credits: [
        { who: "schubert", role: "composer" },
        { who: "muller", role: "poet" },
      ],
      aliases: ["Winter Journey"],
      parts: winterreise(),
      recs: [
        {
          title: "Fischer-Dieskau / Moore, 1962",
          tags: ["studio", "recorded=1962", "label=EMI", "baritone", "incomplete", "missing_tracks"],
          credits: [
            { who: "fischer_dieskau", role: "singer", detail: "baritone" },
            { who: "moore", role: "performer", detail: "piano" },
          ],
          description: "'Gute Nacht' is absent from the iTunes library (23 of 24 songs).",
          tracks: [null, 8153, 8157, 8161, 8165, 8169, 8173, 8177, 8181, 8185, 8189, 8193, 8197, 8201, 8205, 8209, 8213, 8217, 8221, 8225, 8229, 8233, 8235, 8237],
        },
      ],
    },
    // -------------------------------------------------------------- Schumann
    {
      title: "Kreisleriana, Op. 16",
      tags: ["solo_piano", "romantic", "opus=16", "composed=1838", "dedicatee=Frédéric Chopin"],
      credits: [{ who: "schumann", role: "composer" }],
      aliases: ["Kreisleriana: Fantasien für das Pianoforte"],
      description: "Eight fantasy pieces after E. T. A. Hoffmann's Kapellmeister Kreisler.",
      parts: mvts([
        ["Äußerst bewegt", ["key=D minor"]], ["Sehr innig und nicht zu rasch", ["key=B flat major"]], ["Sehr aufgeregt", ["key=G minor"]],
        ["Sehr langsam", ["key=B flat major"]], ["Sehr lebhaft", ["key=G minor"]], ["Sehr langsam", ["key=B flat major"]],
        ["Sehr rasch", ["key=C minor"]], ["Schnell und spielend", ["key=G minor"]],
      ]),
      recs: [
        {
          title: "Vladimir Horowitz, New York 1985",
          tags: ["studio", "recorded=1985", "label=Deutsche Grammophon"],
          credits: [{ who: "horowitz", role: "performer", detail: "piano" }],
          tracks: ids(6759, 8),
        },
        {
          title: "Martha Argerich, 1983",
          tags: ["studio", "recorded=1983", "label=Deutsche Grammophon", "needs_review"],
          credits: [{ who: "argerich", role: "performer", detail: "piano" }],
          description: "iTunes gives No. 3 the same title as No. 2; the audio is correct.",
          tracks: ids(17675, 8),
        },
        {
          title: "Vladimir Ashkenazy, 1992",
          tags: ["studio", "recorded=1992", "label=Decca"],
          credits: [{ who: "ashkenazy", role: "performer", detail: "piano" }],
          tracks: ids(8577, 8),
        },
      ],
    },
    // ---------------------------------------------------------------- Wagner
    {
      title: "Der Ring des Nibelungen",
      tags: ["cycle", "opera", "music_drama", "romantic", "catalog=WWV 86", "composed=1874", "premiered=1876", "language=German", "mythology"],
      credits: [
        { who: "wagner", role: "composer" },
        { who: "wagner", role: "librettist" },
      ],
      aliases: ["The Ring", "Ring Cycle"],
      description: "Only Die Walküre is populated with recordings in this sample; the other three operas exist in the library.",
      parts: [
        { title: "Das Rheingold", tags: ["opera", "catalog=WWV 86A", "premiered=1869"] },
        {
          title: "Die Walküre",
          tags: ["opera", "catalog=WWV 86B", "composed=1856", "premiered=1870"],
          aliases: ["The Valkyrie"],
          parts: [
            {
              title: "Act I",
              tags: ["act"],
              parts: [
                { title: "Vorspiel", tags: ["prelude", "orchestra"] },
                { title: "Scene 1", tags: ["scene"], parts: nums(["Wes Herd dies auch sei", "Müd am Herd fand ich den Mann"]) },
                { title: "Scene 2", tags: ["scene"], parts: nums(["Friedmund darf ich nicht heißen", "Ich weiß ein wildes Geschlecht", "Ein Schwert verhieß mir der Vater"]) },
                {
                  title: "Scene 3",
                  tags: ["scene"],
                  parts: [
                    ...nums(["Schläfst du, Gast?", "Der Männer Sippe saß hier im Saal"]),
                    { title: "Winterstürme wichen dem Wonnemond", tags: ["vocal_number", "aria", "tenor", "character=Siegmund", "key=B flat major"], aliases: ["Siegmund's Spring Song"] },
                    { title: "Du bist der Lenz", tags: ["vocal_number", "aria", "soprano", "character=Sieglinde"] },
                    ...nums(["War Wälse dein Vater", "Siegmund heiß ich"]),
                  ],
                },
              ],
            },
            {
              title: "Act II",
              tags: ["act"],
              parts: [
                { title: "Vorspiel", tags: ["prelude", "orchestra"] },
                { title: "Scene 1", tags: ["scene"], parts: nums(["Nun zäume dein Ross, reisige Maid!", "Dir rat ich, Vater, rüste dich selbst", "Der alte Sturm, die alte Müh!", "So ist es denn aus mit den ewigen Göttern", "In wildem Leiden erwuchs er sich selbst", "Was verlangst du?"]) },
                { title: "Scene 2", tags: ["scene"], parts: nums(["Schlimm, fürcht ich, schloss der Streit", "O heilige Schmach!", "Als junger Liebe Lust mir verblich", "O sag, künde, was soll nun dein Kind?"]) },
                { title: "Scene 3", tags: ["scene"], parts: nums(["Raste nun hier; gönne dir Ruh!"]) },
                { title: "Scene 4", tags: ["scene"], parts: nums(["Siegmund! Sieh auf mich!", "Zauberfest bezähmt ein Schlaf der Holden"]) },
                { title: "Scene 5", tags: ["scene"], parts: nums(["Kehrte der Vater nur heim!", "Wehwalt! Wehwalt! Steh mir zum Streit", "Geh hin, Knecht! Knie vor Fricka"]) },
              ],
            },
            {
              title: "Act III",
              tags: ["act"],
              parts: [
                { title: "Vorspiel – Walkürenritt: Hojotoho!", tags: ["prelude", "orchestra", "key=B minor"], aliases: ["Ride of the Valkyries", "Ritt der Walküren"] },
                { title: "Scene 1", tags: ["scene"], parts: nums(["Nach dem Tann lenkt sie das taumelnde Ross", "Schützt mich und helft in höchster Not!", "Nicht sehre dich Sorge um mich!", "So fliehe denn eilig und fliehe allein!", "Steh, Brünnhild!"]) },
                { title: "Scene 2", tags: ["scene"], parts: nums(["Hier bin ich, Vater"]) },
                {
                  title: "Scene 3",
                  tags: ["scene"],
                  parts: [
                    ...nums(["War es so schmählich, was ich verbrach", "Als Fricka den eignen Sinn dir entfremdet", "So tatest du, was so gern zu tun ich begehrt", "Wohl taugte dir nicht die tör'ge Maid", "Und dass ich ihm in Stücken schlug!"]),
                    { title: "Leb wohl, du kühnes, herrliches Kind!", tags: ["vocal_number", "bass_baritone", "character=Wotan"], aliases: ["Wotan's Farewell", "Wotans Abschied"] },
                    ...nums(["Der Augen leuchtendes Paar", "Loge, hör! Lausche hieher!"]),
                  ],
                },
              ],
            },
          ],
        },
        { title: "Siegfried", tags: ["opera", "catalog=WWV 86C", "premiered=1876"] },
        { title: "Götterdämmerung", tags: ["opera", "catalog=WWV 86D", "premiered=1876"], aliases: ["Twilight of the Gods"] },
      ],
      recs: [
        {
          of: ["Die Walküre"],
          title: "Solti / Vienna Philharmonic, 1965",
          tags: ["studio", "stereo", "recorded=1965", "label=Decca", "venue=Sofiensaal, Vienna", "reference_recording", "complete"],
          credits: [
            { who: "solti", role: "conductor" },
            { who: "vpo", role: "group" },
            { who: "nilsson", role: "singer", detail: "Brünnhilde (soprano)" },
            { who: "hotter", role: "singer", detail: "Wotan (bass-baritone)" },
            { who: "king", role: "singer", detail: "Siegmund (tenor)" },
            { who: "crespin", role: "singer", detail: "Sieglinde (soprano)" },
            { who: "frick", role: "singer", detail: "Hunding (bass)" },
            { who: "ludwig", role: "singer", detail: "Fricka (mezzo-soprano)" },
          ],
          tracks: ids(9903, 44),
        },
      ],
    },
    // ---------------------------------------------------------------- Brahms
    {
      title: "Ein deutsches Requiem, Op. 45",
      tags: ["sacred", "choral", "orchestra", "soloists", "romantic", "lutheran", "death", "opus=45", "composed=1868", "premiered=1868", "language=German", "text_source=Luther Bible"],
      credits: [{ who: "brahms", role: "composer" }],
      aliases: ["A German Requiem"],
      description: "Deliberately not tagged `requiem`: that tag implies `mass` and `liturgical`, and this is a non-liturgical work on texts Brahms chose himself.",
      parts: mvts([
        ["Selig sind, die da Leid tragen", ["choral", "key=F major"]],
        ["Denn alles Fleisch, es ist wie Gras", ["choral", "funeral_march", "key=B flat minor"]],
        ["Herr, lehre doch mich", ["choral", "baritone", "fugue", "key=D minor"]],
        ["Wie lieblich sind deine Wohnungen", ["choral", "key=E flat major"]],
        ["Ihr habt nun Traurigkeit", ["choral", "soprano", "key=G major"]],
        ["Denn wir haben hie keine bleibende Statt", ["choral", "baritone", "fugue", "key=C minor"]],
        ["Selig sind die Toten", ["choral", "key=F major"]],
      ]),
      recs: [
        {
          title: "Karajan / Vienna Philharmonic, 1983",
          tags: ["studio", "recorded=1983", "label=Deutsche Grammophon"],
          credits: [
            { who: "karajan", role: "conductor" },
            { who: "vpo", role: "group" },
            { who: "singverein", role: "group" },
            { who: "hendricks", role: "singer", detail: "soprano" },
            { who: "van_dam", role: "singer", detail: "baritone" },
          ],
          tracks: ids(4977, 7),
        },
        {
          title: "Gardiner / Orchestre Révolutionnaire et Romantique, 1990",
          tags: ["hip", "studio", "recorded=1990", "label=Philips"],
          credits: [
            { who: "gardiner", role: "conductor" },
            { who: "orr", role: "group" },
            { who: "monteverdi", role: "group" },
            { who: "margiono", role: "singer", detail: "soprano" },
            { who: "gilfry", role: "singer", detail: "baritone" },
          ],
          tracks: ids(4991, 7),
        },
      ],
    },
    // ----------------------------------------------------------------- Verdi
    {
      title: "Messa da Requiem",
      tags: ["requiem", "orchestra", "soloists", "romantic", "catholic", "composed=1874", "premiered=1874", "language=Latin", "dedicatee=Alessandro Manzoni"],
      credits: [{ who: "verdi", role: "composer" }],
      aliases: ["Verdi Requiem", "Manzoni Requiem"],
      parts: [
        { title: "Requiem e Kyrie", tags: ["movement", "kyrie", "key=A minor"] },
        {
          title: "Dies irae",
          tags: ["dies_irae", "key=G minor"],
          parts: mvts(["Dies irae", "Tuba mirum", "Liber scriptus", "Quid sum miser", "Rex tremendae", "Recordare", "Ingemisco", "Confutatis", "Lacrymosa"]),
        },
        { title: "Offertorio", tags: ["offertorium"], parts: mvts(["Domine Jesu Christe", "Hostias"]) },
        { title: "Sanctus", tags: ["sanctus", "fugue", "key=F major"] },
        { title: "Agnus Dei", tags: ["agnus_dei", "key=C major"] },
        { title: "Lux aeterna", tags: ["lux_aeterna", "key=B flat major"] },
        { title: "Libera me", tags: ["libera_me", "key=C minor"], parts: mvts(["Libera me", "Dies irae", "Requiem aeternam", ["Libera me (fuga)", ["fugue"]]]) },
      ],
      recs: [
        {
          title: "Karajan / Berlin Philharmonic, 1972",
          tags: ["studio", "recorded=1972", "label=Deutsche Grammophon"],
          credits: [
            { who: "karajan", role: "conductor" },
            { who: "bpo", role: "group" },
            { who: "singverein", role: "group" },
            { who: "freni", role: "singer", detail: "soprano" },
            { who: "ludwig", role: "singer", detail: "mezzo-soprano" },
            { who: "cossutta", role: "singer", detail: "tenor" },
            { who: "ghiaurov", role: "singer", detail: "bass" },
          ],
          description: "The Offertorio is one track; the whole Libera me is one track.",
          tracks: [2843, ...ids(2845, 9), { id: 2863, covers: 2 }, 2865, 2867, 2869, { id: 2871, covers: 4 }],
        },
        {
          title: "Solti / Vienna Philharmonic, 1967",
          tags: ["studio", "recorded=1967", "label=Decca", "needs_review"],
          credits: [
            { who: "solti", role: "conductor" },
            { who: "vpo", role: "group" },
            { who: "vsoc", role: "group" },
            { who: "sutherland", role: "singer", detail: "soprano" },
            { who: "horne", role: "singer", detail: "mezzo-soprano" },
            { who: "pavarotti", role: "singer", detail: "tenor" },
            { who: "talvela", role: "singer", detail: "bass" },
          ],
          description: "iTunes artist fields on disc 2 are garbage (Bonynge / New York City Opera / a 1950s Vienna cast). Credits here are from the Decca booklet.",
          tracks: [24615, ...ids(24617, 9), 24635, 24637, 24639, 24641, 24643, 24645, 24647, 24649, 24651],
        },
      ],
    },
    // ---------------------------------------------------------------- Mahler
    {
      title: "Symphony No. 5",
      tags: ["symphony", "late_romantic", "key=C sharp minor", "number=5", "composed=1902", "premiered=1904"],
      credits: [{ who: "mahler", role: "composer" }],
      description: "Five movements grouped by Mahler into three Parts.",
      parts: [
        { title: "Part I", tags: ["act"], parts: [
          { title: "Trauermarsch. In gemessenem Schritt. Streng. Wie ein Kondukt", tags: ["funeral_march", "key=C sharp minor", "trumpet"] },
          { title: "Stürmisch bewegt, mit größter Vehemenz", tags: ["movement", "key=A minor"] },
        ] },
        { title: "Part II", tags: ["act"], parts: [
          { title: "Scherzo. Kräftig, nicht zu schnell", tags: ["scherzo", "key=D major", "horn"] },
        ] },
        { title: "Part III", tags: ["act"], parts: [
          { title: "Adagietto. Sehr langsam", tags: ["adagio", "key=F major", "strings", "harp"], aliases: ["Adagietto"] },
          { title: "Rondo-Finale. Allegro", tags: ["rondo", "finale", "key=D major"] },
        ] },
      ],
      recs: [
        {
          title: "Rattle / Berlin Philharmonic, 2002",
          tags: ["live", "recorded=2002", "label=EMI"],
          credits: [{ who: "rattle", role: "conductor" }, { who: "bpo", role: "group" }],
          description: "Rattle's inaugural concerts as chief conductor, September 2002.",
          tracks: [7073, 7079, 7085, 7091, 7095],
        },
        {
          title: "Bernstein / Vienna Philharmonic, 1987",
          tags: ["live", "recorded=1987", "label=Deutsche Grammophon"],
          credits: [{ who: "bernstein", role: "conductor" }, { who: "vpo", role: "group" }],
          tracks: ids(7137, 5),
        },
      ],
    },
    // ---------------------------------------------------------- Shostakovich
    {
      title: "String Quartet No. 8 in C minor, Op. 110",
      tags: ["string_quartet", "twentieth_century", "key=C minor", "opus=110", "number=8", "composed=1960", "death", "political", "dedicatee=To the victims of fascism and war"],
      credits: [{ who: "shostakovich", role: "composer" }],
      description: "Built on the composer's DSCH motto; written in three days in Dresden.",
      parts: mvts([["Largo", ["key=C minor"]], ["Allegro molto", ["key=G sharp minor"]], ["Allegretto", ["key=G minor"]], ["Largo", ["key=C sharp minor"]], ["Largo", ["key=C minor"]]]),
      recs: [
        {
          title: "Rubio Quartet",
          tags: ["studio", "label=Brilliant Classics"],
          credits: [{ who: "rubio", role: "group" }],
          tracks: ids(13733, 5),
        },
      ],
    },
    // -------------------------------------------------------------- Messiaen
    {
      title: "La Nativité du Seigneur",
      tags: ["organ_work", "twentieth_century", "sacred", "catholic", "nativity", "composed=1935", "language=French"],
      credits: [{ who: "messiaen", role: "composer" }],
      aliases: ["The Nativity of the Lord"],
      description: "Nine meditations for organ.",
      parts: mvts(["La Vierge et l'Enfant", "Les Bergers", "Desseins éternels", "Le Verbe", "Les Enfants de Dieu", "Les Anges", "Jésus accepte la souffrance", "Les Mages", ["Dieu parmi nous", ["finale"]]]),
      recs: [
        {
          title: "Olivier Latry, Notre-Dame de Paris, 2000",
          tags: ["studio", "recorded=2000", "label=Deutsche Grammophon", "venue=Notre-Dame de Paris"],
          credits: [{ who: "latry", role: "performer", detail: "organ" }],
          tracks: ids(12781, 9),
        },
      ],
    },
    // ------------------------------------------------------------------ Pärt
    {
      title: "Tabula Rasa",
      tags: ["double_concerto", "violin", "prepared_piano", "string_orchestra", "contemporary", "composed=1977", "dedicatee=Gidon Kremer and Tatjana Grindenko"],
      credits: [{ who: "part", role: "composer" }],
      description: "Two movements, tintinnabuli style.",
      parts: [
        { title: "Ludus. Con moto", tags: ["ludus", "key=A minor"] },
        { title: "Silentium. Senza moto", tags: ["silentium", "key=D minor"] },
      ],
      recs: [
        {
          title: "Kremer / Grindenko / Schnittke / Lithuanian CO / Sondeckis, 1977",
          tags: ["recorded=1977", "single_track", "label=ECM", "reference_recording"],
          credits: [
            { who: "kremer", role: "soloist", detail: "violin" },
            { who: "grindenko", role: "soloist", detail: "violin" },
            { who: "schnittke", role: "performer", detail: "prepared piano" },
            { who: "lco", role: "group" },
            { who: "sondeckis", role: "conductor" },
          ],
          description: "Both movements on one 26-minute track, so this rec has no children.",
          whole: [7647],
        },
        {
          title: "Angèle Dubeau / La Pietà",
          tags: ["studio", "label=Analekta", "recorded=2009"],
          credits: [
            { who: "dubeau", role: "soloist", detail: "violin" },
            { who: "dubeau", role: "leader" },
            { who: "lapieta", role: "group" },
          ],
          tracks: [20739, 20741],
        },
      ],
    },
    // ------------------------------------------------------------------ Jazz
    {
      title: "Night and Day",
      tags: ["jazz_standard", "show_tune", "composed=1932", "key=E flat major", "written_for=Gay Divorce (musical)", "love_song"],
      credits: [{ who: "porter", role: "composer" }, { who: "porter", role: "lyricist" }],
      recs: [
        {
          title: "Oscar Peterson Trio, Cole Porter Song Book, 1959",
          tags: ["studio", "recorded=1959", "label=Verve", "jazz_trio"],
          credits: [
            { who: "optrio", role: "group" },
            { who: "peterson", role: "performer", detail: "piano" },
            { who: "rbrown", role: "performer", detail: "bass" },
            { who: "thigpen", role: "performer", detail: "drums" },
          ],
          whole: [13071],
        },
        {
          title: "Oscar Peterson, on Jazz Manifesto",
          tags: ["compilation", "needs_review"],
          credits: [{ who: "peterson", role: "performer", detail: "piano" }],
          description: "Compilation with no session data in iTunes; recording date and personnel unknown.",
          whole: [24263],
        },
        {
          title: "Oscar Peterson, on The Dazzling Oscar Peterson",
          tags: ["compilation", "needs_review"],
          credits: [{ who: "peterson", role: "performer", detail: "piano" }],
          whole: [24421],
        },
      ],
    },
    {
      title: "Take Five",
      tags: ["jazz_standard", "cool_jazz", "composed=1959", "key=E flat minor", "meter=5/4"],
      credits: [{ who: "desmond", role: "composer" }],
      description: "Written by the quartet's saxophonist, not its leader.",
      recs: [
        {
          title: "The Dave Brubeck Quartet, Time Out, 1959",
          tags: ["studio", "recorded=1959", "label=Columbia", "original_recording", "jazz_quartet"],
          credits: [
            { who: "brubeckq", role: "group" },
            { who: "desmond", role: "soloist", detail: "alto saxophone" },
            { who: "brubeck", role: "performer", detail: "piano" },
            { who: "morello", role: "soloist", detail: "drums" },
            { who: "wright", role: "performer", detail: "bass" },
          ],
          whole: [15673],
        },
      ],
    },
    {
      title: "West End Blues",
      tags: ["jazz_standard", "blues", "trad_jazz", "composed=1928", "key=E flat major"],
      credits: [{ who: "oliver", role: "composer" }, { who: "cwilliams", role: "lyricist" }],
      recs: [
        {
          title: "Louis Armstrong and His Hot Five, 1928",
          tags: ["historical_recording", "studio", "recorded=1928", "label=OKeh", "reference_recording"],
          credits: [
            { who: "hotfive", role: "group" },
            { who: "armstrong", role: "soloist", detail: "trumpet, vocals" },
            { who: "hines", role: "performer", detail: "piano" },
          ],
          description: "The opening cadenza is one of the most famous in jazz.",
          whole: [18249],
        },
      ],
    },
    {
      title: "Go Down, Moses",
      tags: ["spiritual", "traditional", "biblical", "folk", "language=English"],
      aliases: ["Let My People Go"],
      description: "No composer credit: a traditional African-American spiritual, first published 1872.",
      recs: [
        {
          title: "Louis Armstrong, Louis and the Good Book, 1958",
          tags: ["studio", "recorded=1958", "label=Decca", "gospel"],
          credits: [
            { who: "armstrong", role: "singer", detail: "vocals, trumpet" },
            { who: "allstars", role: "group" },
            { who: "syoliverchoir", role: "group" },
            { who: "sy_oliver", role: "arranger" },
          ],
          whole: [18199],
        },
      ],
    },
    // ------------------------------------------------------------- Pop / rock
    {
      title: "Yesterday",
      tags: ["popular_song", "composed=1965", "key=F major", "love_song"],
      credits: [{ who: "lennon", role: "composer", detail: "credited; written by McCartney" }, { who: "mccartney", role: "composer" }],
      recs: [
        {
          title: "The Beatles, 1965",
          tags: ["studio", "recorded=1965", "label=Parlophone", "original_recording", "strings"],
          credits: [{ who: "beatles", role: "group" }, { who: "mccartney", role: "singer", detail: "vocals, acoustic guitar" }],
          description: "McCartney alone with a string quartet — the other Beatles do not play.",
          whole: [14705],
        },
        {
          title: "Oscar Peterson, Motions & Emotions, 1969",
          tags: ["cover", "arrangement", "orchestra", "studio", "recorded=1969", "label=MPS", "instrumental_version"],
          credits: [{ who: "peterson", role: "performer", detail: "piano" }, { who: "ogerman", role: "arranger" }, { who: "ogerman", role: "conductor" }],
          whole: [25539],
        },
      ],
    },
    {
      title: "My Generation",
      tags: ["rock_song", "composed=1965", "key=G major", "political"],
      credits: [{ who: "townshend", role: "composer" }],
      recs: [
        {
          title: "The Who, 1965 (original mono)",
          tags: ["studio", "recorded=1965", "mono", "label=Brunswick", "original_recording"],
          credits: [
            { who: "who", role: "group" },
            { who: "daltrey", role: "singer", detail: "vocals" },
            { who: "townshend", role: "performer", detail: "guitar" },
            { who: "entwistle", role: "soloist", detail: "bass guitar" },
            { who: "moon", role: "performer", detail: "drums" },
          ],
          whole: [16741],
        },
      ],
    },
    {
      title: "Blowin' in the Wind",
      tags: ["folk_song", "protest_song", "composed=1962", "key=D major"],
      credits: [{ who: "dylan", role: "composer" }, { who: "dylan", role: "lyricist" }],
      recs: [
        {
          title: "Peter, Paul and Mary, In the Wind, 1963",
          tags: ["cover", "studio", "recorded=1963", "label=Warner Bros.", "chart_peak=2", "vocal_group"],
          credits: [{ who: "ppm", role: "group" }],
          whole: [15661],
        },
      ],
    },
    {
      title: "The Gnu Song",
      tags: ["comic_song", "cabaret", "composed=1956", "humor", "language=English"],
      credits: [{ who: "flanders", role: "lyricist" }, { who: "swann", role: "composer" }],
      recs: [
        {
          title: "Flanders and Swann, At the Drop of a Hat, 1957",
          tags: ["live", "recorded=1957", "label=Parlophone", "venue=Fortune Theatre, London"],
          credits: [{ who: "fs", role: "group" }, { who: "flanders", role: "singer" }, { who: "swann", role: "performer", detail: "piano" }],
          whole: [3197],
        },
      ],
    },
    // --------------------------------------------------------------- Holiday
    {
      title: "White Christmas",
      tags: ["popular_song", "christmas", "composed=1942", "film=Holiday Inn", "key=C major"],
      credits: [{ who: "berlin", role: "composer" }, { who: "berlin", role: "lyricist" }],
      recs: [
        {
          title: "Bing Crosby, 1947",
          tags: ["studio", "recorded=1947", "label=Decca", "reference_recording"],
          credits: [{ who: "crosby", role: "singer" }, { who: "trotter", role: "group" }],
          description: "The 1947 re-recording that replaced the worn 1942 master; the best-selling single of all time.",
          whole: [18003],
        },
        {
          title: "Frank Sinatra, A Jolly Christmas, 1957",
          tags: ["cover", "studio", "recorded=1957", "label=Capitol", "remastered"],
          credits: [{ who: "sinatra", role: "singer" }, { who: "jenkins", role: "arranger" }, { who: "jenkins", role: "conductor" }],
          whole: [17967],
        },
        {
          title: "Charlie Parker, Royal Roost broadcast, 1948",
          tags: ["cover", "live", "instrumental_version", "bebop", "recorded=1948", "label=Savoy", "venue=Royal Roost, New York"],
          credits: [{ who: "parker", role: "soloist", detail: "alto saxophone" }],
          whole: [16671],
        },
      ],
    },
    // ------------------------------------------------------------------ Film
    {
      title: "The English Patient (main theme)",
      tags: ["film_score", "main_theme", "film=The English Patient", "composed=1996", "orchestra"],
      credits: [{ who: "yared", role: "composer" }],
      recs: [
        {
          title: "Academy of St Martin in the Fields / Rabinowitz, 1996",
          tags: ["studio", "recorded=1996", "label=Fantasy"],
          credits: [{ who: "asmf", role: "group" }, { who: "rabinowitz", role: "conductor" }],
          whole: [5951],
        },
      ],
    },
  ],
};

// ---------------------------------------------------------------- helpers

/** Messiah numbers: [no, title, form tag, ...voice tags]. */
function messiahNumbers(rows: [number, string, string, ...string[]][]): CompSpec[] {
  return rows.map(([n, title, form, ...voices]) => ({
    title: `${n}. ${title}`,
    tags: [form, ...voices, `number=${n}`],
  }));
}

/** Opera numbers named by their first line. */
function nums(titles: string[]): CompSpec[] {
  return titles.map((t) => ({ title: t, tags: ["vocal_number"] }));
}

function winterreise(): CompSpec[] {
  const songs: [string, string?][] = [
    ["Gute Nacht", "D minor"], ["Die Wetterfahne", "A minor"], ["Gefrorne Tränen", "F minor"], ["Erstarrung", "C minor"], ["Der Lindenbaum", "E major"],
    ["Wasserflut"], ["Auf dem Flusse", "E minor"], ["Rückblick", "G minor"], ["Irrlicht", "B minor"], ["Rast"], ["Frühlingstraum", "A major"], ["Einsamkeit"],
    ["Die Post", "E flat major"], ["Der greise Kopf", "C minor"], ["Die Krähe", "C minor"], ["Letzte Hoffnung", "E flat major"], ["Im Dorfe", "D major"], ["Der stürmische Morgen", "D minor"],
    ["Täuschung", "A major"], ["Der Wegweiser", "G minor"], ["Das Wirtshaus", "F major"], ["Mut!", "G minor"], ["Die Nebensonnen", "A major"], ["Der Leiermann", "A minor"],
  ];
  return songs.map(([title, key], i) => ({ title: `${i + 1}. ${title}`, tags: ["lied", `number=${i + 1}`, ...(key ? [`key=${key}`] : [])] }));
}
