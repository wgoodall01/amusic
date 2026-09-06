/**
 * Dump raw iTunes track records matching (album, name) substring filters as TSV,
 * for handing to an import agent.
 * Usage: bun scripts/dump-tracks.ts <library.xml> <out.tsv> <filters.json>
 *   filters.json: [{ "label": "...", "album"?: "substr", "name"?: "substr", "composer"?: "substr" }, ...]
 */
import { readFileSync, writeFileSync } from "node:fs";
import { loadLibrary, type Track } from "../src/itunes/library.ts";

const [xml, out, filtersPath] = process.argv.slice(2);
const filters: { label: string; album?: string; name?: string; composer?: string }[] = JSON.parse(readFileSync(filtersPath, "utf8"));
const lib = loadLibrary(xml);
const has = (s: string | undefined, q: string | undefined) => q === undefined || (s ?? "").toLowerCase().includes(q.toLowerCase());

const cols = ["group", "trackId", "persistentId", "album", "albumArtist", "disc", "discCount", "track", "trackCount", "name", "artist", "composer", "genre", "year", "totalTimeMs", "sampleRate", "kind", "bitRate", "size", "grouping", "work", "comments", "location"] as const;
const rows: string[] = [cols.join("\t")];
let n = 0;
const seen = new Set<string>();
for (const f of filters) {
  const hits = lib.tracks
    .filter((t) => has(t.album, f.album) && has(t.name, f.name) && has(t.composer, f.composer))
    .filter((t) => !seen.has(`${f.label}:${t.trackId}`) && seen.add(`${f.label}:${t.trackId}`))
    .sort((a, b) => (a.album ?? "").localeCompare(b.album ?? "") || (a.discNumber ?? 0) - (b.discNumber ?? 0) || (a.trackNumber ?? 0) - (b.trackNumber ?? 0));
  console.log(`${String(hits.length).padStart(4)}  ${f.label}`);
  n += hits.length;
  for (const t of hits) {
    const v: Record<string, unknown> = {
      group: f.label, trackId: t.trackId, persistentId: t.persistentId, album: t.album, albumArtist: t.albumArtist, disc: t.discNumber, discCount: t.discCount,
      track: t.trackNumber, trackCount: t.trackCount, name: t.name, artist: t.artist, composer: t.composer, genre: t.genre, year: t.year, totalTimeMs: t.totalTimeMs,
      sampleRate: t.sampleRate, kind: t.kind, bitRate: t.bitRate, size: t.size, grouping: t.grouping, work: t.work, comments: t.comments, location: t.location,
    };
    rows.push(cols.map((c) => String(v[c] ?? "").replace(/[\t\n]/g, " ")).join("\t"));
  }
}
writeFileSync(out, rows.join("\n") + "\n");
console.log(`${n} tracks → ${out}`);
