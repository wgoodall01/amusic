/**
 * Exploration script: parse the iTunes library and print summary statistics.
 * Usage: bun scripts/explore.ts <path-to-Library.xml> [section]
 */
import { loadLibrary, type Track } from "../src/itunes/library.ts";

const path = process.argv[2] ?? "data/iTunes Library.xml";
const section = process.argv[3] ?? "summary";
const lib = loadLibrary(path);

const count = <T>(items: T[], key: (t: T) => string | undefined) => {
  const m = new Map<string, number>();
  for (const it of items) {
    const k = key(it);
    if (k === undefined) continue;
    m.set(k, (m.get(k) ?? 0) + 1);
  }
  return [...m.entries()].sort((a, b) => b[1] - a[1]);
};
const top = (pairs: [string, number][], n: number) =>
  pairs.slice(0, n).map(([k, v]) => `${String(v).padStart(6)}  ${k}`).join("\n");

const music = lib.tracks.filter((t) => !t.podcast && !t.movie && !t.hasVideo);

if (section === "summary") {
  console.log(`iTunes ${lib.applicationVersion} exported ${lib.date?.toISOString()}`);
  console.log(`tracks: ${lib.tracks.length} (music: ${music.length}), playlists: ${lib.playlists.length}`);
  console.log(`\n== Genres ==\n${top(count(music, (t) => t.genre), 40)}`);
  console.log(`\n== Composers (top 60) ==\n${top(count(music, (t) => t.composer), 60)}`);
  console.log(`\n== Artists (top 40) ==\n${top(count(music, (t) => t.artist), 40)}`);
  console.log(`\n== Album Artists (top 20) ==\n${top(count(music, (t) => t.albumArtist), 20)}`);
  console.log(`\n== Kinds ==\n${top(count(music, (t) => t.kind), 10)}`);
  console.log(`\n== Distinct albums: ${new Set(music.map((t) => t.album)).size}`);
  console.log(`\n== Groupings ==\n${top(count(music, (t) => t.grouping), 30)}`);
  console.log(`\n== Work field ==\n${top(count(music, (t) => t.work), 10)}`);
  console.log(`\n== Playlists ==`);
  for (const p of lib.playlists) {
    console.log(`${p.smart ? "S" : p.folder ? "F" : " "} ${String(p.trackIds.length).padStart(5)}  ${p.name}${p.distinguishedKind ? ` [dk=${p.distinguishedKind}]` : ""}`);
  }
} else if (section === "albums") {
  // Albums for a given genre substring: argv[4]
  const g = process.argv[4]?.toLowerCase();
  const byAlbum = new Map<string, Track[]>();
  for (const t of music) {
    if (g && !(t.genre ?? "").toLowerCase().includes(g)) continue;
    const k = `${t.album} :: ${t.albumArtist ?? t.artist}`;
    byAlbum.set(k, [...(byAlbum.get(k) ?? []), t]);
  }
  for (const [k, ts] of [...byAlbum.entries()].sort((a, b) => b[1].length - a[1].length)) {
    const composers = [...new Set(ts.map((t) => t.composer))].slice(0, 4).join(" | ");
    console.log(`${String(ts.length).padStart(4)}  ${k}   {${composers}}`);
  }
} else if (section === "tracks") {
  // All tracks whose album, composer, or name contains argv[4]
  const q = process.argv[4]!.toLowerCase();
  const hits = music.filter((t) =>
    [t.album, t.composer, t.name, t.artist].some((s) => s?.toLowerCase().includes(q)),
  );
  hits.sort((a, b) =>
    (a.album ?? "").localeCompare(b.album ?? "") ||
    (a.discNumber ?? 0) - (b.discNumber ?? 0) ||
    (a.trackNumber ?? 0) - (b.trackNumber ?? 0),
  );
  for (const t of hits) {
    console.log(
      `${t.trackId}\t${t.album}\t${t.discNumber ?? "-"}.${t.trackNumber ?? "-"}\t${t.name}\t${t.artist}\t${t.composer}\t${t.genre}\t${t.year ?? ""}\t${Math.round((t.totalTimeMs ?? 0) / 1000)}s\t${t.grouping ?? ""}${t.comments ? `\t# ${t.comments}` : ""}`,
    );
  }
}
