/**
 * Apply an import SQL script to a scratch copy of the baseline database and
 * report on what it added and what looks wrong.
 * Usage: bun scripts/check-import.ts import/foo.sql [data/amusic-baseline.sqlite] [tracks.tsv]
 */
import { copyFileSync, readFileSync, rmSync } from "node:fs";
import { Database } from "bun:sqlite";
import { withPrelude } from "../src/db/queries.ts";
import { LINK_TYPES, PROPERTY_DEFS } from "../src/seed/vocabulary.ts";

const KNOWN_LINK_TYPES = new Set(LINK_TYPES.map(([n]) => n));
const KNOWN_PROPERTY_KEYS = new Set([...PROPERTY_DEFS.map(([k]) => k), "album", "disc", "track", "itunes_id"]);

const [sqlPath, baseline = "data/amusic-baseline.sqlite", tsvPath] = process.argv.slice(2);
const scratch = "/tmp/amusic-check.sqlite";
for (const s of ["", "-wal", "-shm"]) rmSync(scratch + s, { force: true });
copyFileSync(baseline, scratch);

const db = new Database(scratch);
db.exec("PRAGMA foreign_keys = ON");
const q = <T = any>(s: string, ...p: any[]) => db.query(withPrelude(s)).all(...p) as T[];
const TABLES = ["comp", "rec", "span", "media", "person", "grp", "tag", "handle", "link", "tagging", "tag_implication", "property"];
const before = Object.fromEntries(TABLES.map((t) => [t, (db.query(`SELECT COUNT(*) AS n FROM ${t}`).get() as { n: number }).n]));
db.exec("CREATE TEMP TABLE pre(id TEXT PRIMARY KEY)");
db.exec("INSERT INTO pre SELECT id FROM node_v");

const sql = readFileSync(sqlPath, "utf8");
const t0 = performance.now();
try {
  db.exec(sql);
} catch (e) {
  console.log(`APPLY FAILED: ${(e as Error).message}`);
  try { db.exec("ROLLBACK"); } catch {}
  process.exit(1);
}
console.log(`apply: OK (${Math.round(performance.now() - t0)} ms, ${sql.split("\n").length} lines)`);
console.log(`integrity_check: ${(db.query("PRAGMA integrity_check").get() as any).integrity_check}`);
const fk = db.query("PRAGMA foreign_key_check").all();
console.log(`foreign_key_check: ${fk.length ? JSON.stringify(fk.slice(0, 5)) : "OK"}`);

console.log("\n== rows added ==");
for (const [t, n] of Object.entries(before)) {
  const after = (db.query(`SELECT COUNT(*) AS n FROM ${t}`).get() as { n: number }).n;
  if (after !== n) console.log(`  ${t.padEnd(16)} +${after - n}`);
}
const NEW = "id NOT IN (SELECT id FROM pre)";

const links = (id: string, types?: string[]) =>
  q<{ type: string; name: string; label: string | null }>("SELECT l.type, n.name, l.label FROM link l JOIN node_v n ON n.id = l.to_id WHERE l.on_id = ? ORDER BY l.type, l.sort_order", id)
    .filter((l) => !types || types.includes(l.type)).map((l) => `${l.name}${l.label ? ` (${l.label})` : ""}${types ? "" : ` [${l.type}]`}`).join(", ");
const own = (id: string) => [
  ...q<{ handle: string }>("SELECT h.handle FROM tagging g JOIN handle h ON h.id = g.tag_id WHERE g.node_id = ? GROUP BY g.tag_id", id).map((t) => t.handle),
  ...q<{ key: string; value: string }>("SELECT key, value FROM property WHERE node_id = ?", id).map((p) => `${p.key}=${p.value}`),
].join(" ");

console.log("\n== new works ==");
for (const w of q(`SELECT w.id, w.name, (SELECT handle FROM handle WHERE id = w.id ORDER BY rowid LIMIT 1) AS handle, (SELECT COUNT(*)-1 FROM comp_ancestor WHERE ancestor_id = w.id) AS parts, (SELECT COUNT(*) FROM rec_comp WHERE comp_id = w.id) AS recs
  FROM comp w WHERE w.parent_id IS NULL AND w.${NEW} ORDER BY w.name`))
  console.log(`  ${w.name} [${w.handle}] — ${links(w.id, ["composed_by"]) || "(no composer)"}  parts=${w.parts} recs=${w.recs}\n        ${own(w.id)}`);

console.log("\n== new recs ==");
for (const r of q(`SELECT n.id, n.name, d.spans, d.files, ROUND(d.length_s/60,1) AS mins,
    (SELECT group_concat(DISTINCT w.name) FROM rec_comp rc JOIN comp w ON w.id = rc.comp_id AND w.parent_id IS NULL WHERE rc.rec_id = n.id) AS works
  FROM rec n LEFT JOIN rec_duration d ON d.rec_id = n.id WHERE n.${NEW} ORDER BY n.name`))
  console.log(`  ${r.name}  of: ${r.works ?? "(nothing)"}  spans=${r.spans ?? 0} files=${r.files ?? 0} ${r.mins ?? "?"}min\n        ${links(r.id) || "(no links)"}\n        ${own(r.id)}`);

console.log("\n== problems ==");
const problems: string[] = [];
const flag = (label: string, rows: any[], fmt: (r: any) => string) => { for (const r of rows) problems.push(`${label}: ${fmt(r)}`); };
flag("work without composed_by link or traditional tag", q(`SELECT id, name FROM comp w WHERE parent_id IS NULL AND ${NEW}
  AND NOT EXISTS (SELECT 1 FROM link WHERE on_id = w.id AND type IN ('composed_by','words_by'))
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN handle h ON h.id = g.tag_id WHERE g.node_id = w.id AND h.handle IN ('traditional','narration','spoken_word'))`), (r) => r.name);
flag("work without a form-category tag", q(`SELECT id, name FROM comp w WHERE parent_id IS NULL AND ${NEW} AND NOT EXISTS (SELECT 1 FROM node_tag nt JOIN tag t ON t.id = nt.tag_id WHERE nt.node_id = w.id AND t.category = 'form')`), (r) => r.name);
{
  const surnames = new Set(q<{ name: string }>("SELECT name FROM person").map((r) => r.name.trim().split(/\s+/).pop()!.toLowerCase()));
  for (const c of q(`SELECT id, name FROM comp WHERE ${NEW} AND name LIKE '%(%'`)) {
    const inner = [...c.name.matchAll(/\(([^)]+)\)/g)].map((m) => m[1].trim().toLowerCase());
    if (inner.some((t) => surnames.has(t))) problems.push(`comp title still carries a performer disambiguator: ${c.name}`);
  }
}
flag("rec with no spans", q(`SELECT id, name FROM rec r WHERE ${NEW} AND NOT EXISTS (SELECT 1 FROM span WHERE rec_id = r.id)`), (r) => r.name);
flag("rec with no links", q(`SELECT id, name FROM rec r WHERE ${NEW} AND NOT EXISTS (SELECT 1 FROM link WHERE on_id = r.id)`), (r) => r.name);
flag("comp-less span without a performance tag", q(`SELECT id, name FROM span s WHERE ${NEW} AND comp_id IS NULL
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN handle h ON h.id = g.tag_id WHERE g.node_id = s.id AND h.handle IN ('applause','spoken_intro','narration','intermission','tuning','encore'))`), (r) => `span "${r.name}"`);
flag("estimated boundary not tagged", q(`SELECT id, rec_id, sort_order FROM span s WHERE ${NEW} AND start_sample > 0
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN handle h ON h.id = g.tag_id WHERE g.node_id = s.id AND h.handle = 'boundary_estimated')`), (r) => `span ${r.id} (rec ${r.rec_id} at ${r.sort_order})`);
flag("leaf comp of a new work with no span in any rec", q(`SELECT c.id, cp.path FROM comp c JOIN comp_path cp ON cp.id = c.id WHERE c.${NEW}
  AND NOT EXISTS (SELECT 1 FROM comp k WHERE k.parent_id = c.id) AND NOT EXISTS (SELECT 1 FROM span_for_comp WHERE comp_id = c.id)`), (r) => r.path);
flag("rec covering only some leaves but not tagged incomplete/excerpt", q(`SELECT id, name FROM rec n WHERE ${NEW}
  AND EXISTS (SELECT 1 FROM rec_comp rc JOIN comp w ON w.id = rc.comp_id AND w.parent_id IS NULL WHERE rc.rec_id = n.id
     AND EXISTS (SELECT 1 FROM comp_ancestor a JOIN comp l ON l.id = a.comp_id WHERE a.ancestor_id = w.id AND NOT EXISTS (SELECT 1 FROM comp k WHERE k.parent_id = l.id)
        AND NOT EXISTS (SELECT 1 FROM span_for_comp sf WHERE sf.comp_id = l.id AND sf.rec_id = n.id)))
  AND NOT EXISTS (SELECT 1 FROM node_tag nt JOIN handle h ON h.id = nt.tag_id WHERE nt.node_id = n.id AND h.handle IN ('incomplete','excerpt'))`), (r) => r.name);
flag("media without sample_rate/duration", q(`SELECT id, name FROM media WHERE ${NEW} AND (sample_rate IS NULL OR duration_samples IS NULL)`), (r) => r.name);
flag("media not used by any span", q(`SELECT id, name FROM media m WHERE ${NEW} AND NOT EXISTS (SELECT 1 FROM span WHERE media_id = m.id) AND NOT EXISTS (SELECT 1 FROM link WHERE type = 'same_performance_as' AND (on_id = m.id OR to_id = m.id))`), (r) => r.name);
flag("person/group without sort_name or handle", q(`SELECT id, name FROM (SELECT id, name, sort_name FROM person UNION ALL SELECT id, name, sort_name FROM grp) n WHERE ${NEW} AND (sort_name IS NULL OR NOT EXISTS (SELECT 1 FROM handle WHERE id = n.id))`), (r) => r.name);
flag("person/group with no links at all", q(`SELECT id, name FROM (SELECT id, name FROM person UNION ALL SELECT id, name FROM grp) n WHERE ${NEW} AND NOT EXISTS (SELECT 1 FROM link WHERE on_id = n.id OR to_id = n.id)`), (r) => r.name);
{
  const last = (n: string) => n.trim().split(/\s+/).pop()!.toLowerCase();
  const oldP = q<{ id: string; name: string }>("SELECT id, name FROM person WHERE id IN (SELECT id FROM pre)");
  for (const a of q<{ id: string; name: string }>(`SELECT id, name FROM person WHERE ${NEW}`)) for (const e of oldP) if (last(a.name) === last(e.name)) problems.push(`possible duplicate person: new "${a.name}" vs existing "${e.name}"`);
  const GENERIC = new Set(["orchestra", "symphony", "philharmonic", "chamber", "choir", "chorus", "singers", "quartet", "ensemble", "band", "players", "his", "and", "the", "of"]);
  const sig = (n: string) => new Set(n.toLowerCase().split(/\W+/).filter((w) => w.length > 2 && !GENERIC.has(w)));
  const oldG = q<{ id: string; name: string }>("SELECT id, name FROM grp WHERE id IN (SELECT id FROM pre)");
  for (const a of q<{ id: string; name: string }>(`SELECT id, name FROM grp WHERE ${NEW}`)) for (const e of oldG) { const sa = sig(a.name), se = sig(e.name); if ([...sa].some((w) => se.has(w))) problems.push(`possible duplicate group: new "${a.name}" vs existing "${e.name}"`); }
}
flag("new tag added to vocabulary", q(`SELECT name, category FROM tag WHERE ${NEW}`), (r) => `${r.name} (${r.category})`);
flag("link type not in the vocabulary", q(`SELECT DISTINCT type FROM link WHERE on_id NOT IN (SELECT id FROM pre)`).filter((r) => !KNOWN_LINK_TYPES.has(r.type)), (r) => r.type);
flag("property key not in the vocabulary", q(`SELECT DISTINCT key FROM property WHERE node_id NOT IN (SELECT id FROM pre)`).filter((r) => !KNOWN_PROPERTY_KEYS.has(r.key)), (r) => r.key);
if (!problems.length) console.log("  none found by automated checks");
for (const p of problems) console.log(`  - ${p}`);

if (tsvPath) {
  const lines = readFileSync(tsvPath, "utf8").trim().split("\n");
  const cols = lines[0].split("\t");
  const iPid = cols.indexOf("persistentId"), iName = cols.indexOf("name"), iGroup = cols.indexOf("group");
  const imported = new Set(q<{ v: string }>(`SELECT value AS v FROM property WHERE key = 'itunes_id' AND node_id NOT IN (SELECT id FROM pre)`).map((r) => r.v));
  const pre = new Set(q<{ v: string }>(`SELECT value AS v FROM property WHERE key = 'itunes_id' AND node_id IN (SELECT id FROM pre)`).map((r) => r.v));
  const skipped = lines.slice(1).map((l) => l.split("\t")).filter((c) => !imported.has(c[iPid]) && !pre.has(c[iPid]));
  console.log(`\n== TSV coverage: ${lines.length - 1} tracks, ${imported.size} imported, ${skipped.length} not imported ==`);
  for (const c of skipped) console.log(`  skipped: [${c[iGroup]}] ${c[iName]}`);
}
db.close();
