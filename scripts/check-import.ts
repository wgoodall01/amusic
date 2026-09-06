/**
 * Apply an import SQL script to a scratch copy of the baseline database and
 * report on what it added and what looks wrong.
 * Usage: bun scripts/check-import.ts import/batch2.sql [data/amusic-baseline.sqlite] [data/batch2-tracks.tsv]
 */
import { copyFileSync, readFileSync, rmSync } from "node:fs";
import { Database } from "bun:sqlite";

const [sqlPath, baseline = "data/amusic-baseline.sqlite", tsvPath = "data/batch2-tracks.tsv"] = process.argv.slice(2);
const scratch = "/tmp/amusic-check.sqlite";
for (const s of ["", "-wal", "-shm"]) rmSync(scratch + s, { force: true });
copyFileSync(baseline, scratch);

const db = new Database(scratch);
db.exec("PRAGMA foreign_keys = ON");
const before = Object.fromEntries(
  ["node", "comp", "rec", "span", "media", "release", "release_item", "person", "ensemble", "credit", "tagging", "tag", "alias", "external_id", "ensemble_member"].map(
    (t) => [t, (db.query(`SELECT COUNT(*) AS n FROM ${t}`).get() as { n: number }).n],
  ),
);
const maxNode = (db.query("SELECT MAX(id) AS m FROM node").get() as { m: number }).m;
const maxTag = (db.query("SELECT MAX(id) AS m FROM tag").get() as { m: number }).m;

const sql = readFileSync(sqlPath, "utf8");
const t0 = performance.now();
let applied = true;
try {
  db.exec(sql);
} catch (e) {
  applied = false;
  console.log(`APPLY FAILED: ${(e as Error).message}`);
  try { db.exec("ROLLBACK"); } catch {}
}
console.log(`apply: ${applied ? "OK" : "FAILED"} (${Math.round(performance.now() - t0)} ms, ${sql.split("\n").length} lines)`);
if (!applied) process.exit(1);

console.log(`integrity_check: ${(db.query("PRAGMA integrity_check").get() as any).integrity_check}`);
const fk = db.query("PRAGMA foreign_key_check").all();
console.log(`foreign_key_check: ${fk.length ? JSON.stringify(fk.slice(0, 5)) : "OK"}`);

console.log("\n== rows added ==");
for (const [t, n] of Object.entries(before)) {
  const after = (db.query(`SELECT COUNT(*) AS n FROM ${t}`).get() as { n: number }).n;
  if (after !== n) console.log(`  ${t.padEnd(16)} +${after - n}`);
}

const q = <T = any>(s: string, ...p: any[]) => db.query(s).all(...p) as T[];
const newNode = `id > ${maxNode}`;

console.log("\n== new works ==");
for (const w of q(`SELECT c.id, c.title,
    (SELECT COUNT(*)-1 FROM comp_ancestor WHERE ancestor_id = c.id) AS parts,
    (SELECT COUNT(*) FROM rec_comp WHERE comp_id = c.id) AS recs,
    (SELECT group_concat(COALESCE(p.name, e.name), ' / ') FROM credit cr LEFT JOIN person p ON p.id = cr.person_id LEFT JOIN ensemble e ON e.id = cr.ensemble_id WHERE cr.node_id = c.id AND cr.role IN ('composer')) AS composer,
    (SELECT group_concat(t.name || COALESCE('=' || g.value, ''), ' ') FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = c.id) AS tags
  FROM comp c WHERE c.parent_id IS NULL AND c.${newNode} ORDER BY c.id`)) {
  console.log(`  [${w.id}] ${w.title}  — ${w.composer ?? "(no composer)"}  parts=${w.parts} recs=${w.recs}\n        tags: ${w.tags ?? "(none)"}`);
}

console.log("\n== new recs ==");
for (const r of q(`SELECT r.id, r.title, d.spans, d.files, ROUND(d.length_s/60,1) AS mins,
    (SELECT group_concat(COALESCE(p.name, e.name) || ' [' || cr.role || COALESCE(': ' || cr.detail, '') || ']', ', ') FROM credit cr LEFT JOIN person p ON p.id = cr.person_id LEFT JOIN ensemble e ON e.id = cr.ensemble_id WHERE cr.node_id = r.id) AS credits,
    (SELECT group_concat(t.name || COALESCE('=' || g.value, ''), ' ') FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = r.id) AS tags,
    (SELECT group_concat(DISTINCT w.title) FROM rec_comp rc JOIN work w ON w.id = rc.comp_id WHERE rc.rec_id = r.id) AS works
  FROM rec r LEFT JOIN rec_duration d ON d.rec_id = r.id WHERE r.${newNode} ORDER BY r.id`)) {
  console.log(`  [${r.id}] ${r.title ?? "(untitled)"}  of: ${r.works ?? "(nothing)"}  spans=${r.spans ?? 0} files=${r.files ?? 0} ${r.mins ?? "?"}min\n        ${r.credits ?? "(no credits)"}\n        tags: ${r.tags ?? "(none)"}`);
}

console.log("\n== problems ==");
const problems: string[] = [];
const flag = (label: string, rows: any[], fmt: (r: any) => string) => { for (const r of rows) problems.push(`${label}: ${fmt(r)}`); };
flag("work without composer credit or traditional tag", q(`SELECT id, title FROM comp c WHERE parent_id IS NULL AND ${newNode}
  AND NOT EXISTS (SELECT 1 FROM credit WHERE node_id = c.id AND role IN ('composer','songwriter'))
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = c.id AND t.name IN ('traditional','narration','spoken_intro'))`), (r) => `[${r.id}] ${r.title}`);
flag("work without a form-category tag", q(`SELECT id, title FROM comp c WHERE parent_id IS NULL AND ${newNode}
  AND NOT EXISTS (SELECT 1 FROM node_tag nt JOIN tag t ON t.id = nt.tag_id WHERE nt.node_id = c.id AND t.category = 'form')`), (r) => `[${r.id}] ${r.title}`);
flag("child comp without position", q(`SELECT id, title FROM comp WHERE parent_id IS NOT NULL AND position IS NULL AND ${newNode}`), (r) => `[${r.id}] ${r.title}`);
{
  // Parenthesised token in a comp title that is somebody's surname → probably "(Slatkin)" left in.
  const surnames = new Set(q(`SELECT name FROM person`).map((r) => r.name.trim().split(/\s+/).pop()!.toLowerCase()));
  for (const c of q(`SELECT id, title FROM comp WHERE ${newNode} AND title LIKE '%(%'`)) {
    const inner = [...c.title.matchAll(/\(([^)]+)\)/g)].map((m) => m[1].trim().toLowerCase());
    if (inner.some((t) => surnames.has(t))) problems.push(`comp title still carries a performer disambiguator: [${c.id}] ${c.title}`);
  }
}
flag("rec with no spans", q(`SELECT id, title FROM rec r WHERE ${newNode} AND NOT EXISTS (SELECT 1 FROM span WHERE rec_id = r.id)`), (r) => `[${r.id}] ${r.title}`);
flag("rec with no credits", q(`SELECT id, title FROM rec r WHERE ${newNode} AND NOT EXISTS (SELECT 1 FROM credit WHERE node_id = r.id)`), (r) => `[${r.id}] ${r.title}`);
flag("rec with no title", q(`SELECT id FROM rec WHERE ${newNode} AND title IS NULL`), (r) => `[${r.id}]`);
flag("span with neither comp nor title", q(`SELECT id, rec_id FROM span WHERE ${newNode} AND comp_id IS NULL AND title IS NULL`), (r) => `span ${r.id} in rec ${r.rec_id}`);
flag("comp-less span without a performance tag", q(`SELECT s.id, s.title FROM span s WHERE s.${newNode} AND s.comp_id IS NULL
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = s.id AND t.name IN ('applause','spoken_intro','narration','intermission','tuning','encore'))`), (r) => `span ${r.id} "${r.title}"`);
flag("estimated boundary not tagged", q(`SELECT s.id, s.rec_id, s.position FROM span s WHERE s.${newNode} AND s.start_sample > 0
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = s.id AND t.name = 'boundary_estimated')`), (r) => `span ${r.id} (rec ${r.rec_id} pos ${r.position})`);
flag("leaf comp of a new work with no span in any rec (missing from all recordings)", q(`SELECT c.id, cp.path FROM comp c JOIN comp_path cp ON cp.id = c.id WHERE c.${newNode}
  AND NOT EXISTS (SELECT 1 FROM comp k WHERE k.parent_id = c.id) AND NOT EXISTS (SELECT 1 FROM span WHERE comp_id = c.id)
  AND NOT EXISTS (SELECT 1 FROM span s JOIN comp_ancestor a ON a.comp_id = c.id WHERE s.comp_id = a.ancestor_id)`), (r) => `[${r.id}] ${r.path}`);
flag("rec covering only some leaves but not tagged incomplete/excerpt", q(`SELECT r.id, r.title FROM rec r WHERE r.${newNode}
  AND EXISTS (SELECT 1 FROM rec_comp rc JOIN comp w ON w.id = rc.comp_id WHERE rc.rec_id = r.id AND w.parent_id IS NULL
     AND EXISTS (SELECT 1 FROM comp_ancestor a JOIN comp l ON l.id = a.comp_id WHERE a.ancestor_id = w.id AND NOT EXISTS (SELECT 1 FROM comp k WHERE k.parent_id = l.id)
        AND NOT EXISTS (SELECT 1 FROM span s WHERE s.rec_id = r.id AND (s.comp_id = l.id OR s.comp_id IN (SELECT ancestor_id FROM comp_ancestor WHERE comp_id = l.id)))))
  AND NOT EXISTS (SELECT 1 FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = r.id AND t.name IN ('incomplete','excerpt'))`), (r) => `[${r.id}] ${r.title}`);
flag("media without sample_rate/duration", q(`SELECT id, source_title FROM media WHERE ${newNode} AND (sample_rate IS NULL OR duration_samples IS NULL)`), (r) => `[${r.id}] ${r.source_title}`);
flag("media not on any release", q(`SELECT id, source_title FROM media m WHERE ${newNode} AND NOT EXISTS (SELECT 1 FROM release_item WHERE media_id = m.id)`), (r) => `[${r.id}] ${r.source_title}`);
flag("media not used by any span", q(`SELECT id, source_title FROM media m WHERE ${newNode} AND NOT EXISTS (SELECT 1 FROM span WHERE media_id = m.id)`), (r) => `[${r.id}] ${r.source_title}`);
flag("person without sort_name", q(`SELECT id, name FROM person WHERE ${newNode} AND sort_name IS NULL`), (r) => `[${r.id}] ${r.name}`);
flag("person with no credits and no ensemble membership", q(`SELECT id, name FROM person p WHERE ${newNode} AND NOT EXISTS (SELECT 1 FROM credit WHERE person_id = p.id) AND NOT EXISTS (SELECT 1 FROM ensemble_member WHERE person_id = p.id)`), (r) => `[${r.id}] ${r.name}`);
{
  // duplicate-person heuristic in JS (SQLite lacks reverse)
  const existing = q(`SELECT id, name FROM person WHERE id <= ${maxNode}`);
  const added = q(`SELECT id, name FROM person WHERE ${newNode}`);
  const last = (n: string) => n.trim().split(/\s+/).pop()!.toLowerCase();
  for (const a of added) for (const e of existing) if (last(a.name) === last(e.name)) problems.push(`possible duplicate person: new [${a.id}] "${a.name}" vs existing [${e.id}] "${e.name}"`);
  const addedE = q(`SELECT id, name FROM ensemble WHERE ${newNode}`);
  const existingE = q(`SELECT id, name FROM ensemble WHERE id <= ${maxNode}`);
  const GENERIC = new Set(["orchestra", "symphony", "philharmonic", "chamber", "choir", "chorus", "singers", "quartet", "ensemble", "band", "players", "his", "and", "the", "of"]);
  const sig = (n: string) => new Set(n.toLowerCase().split(/\W+/).filter((w) => w.length > 2 && !GENERIC.has(w)));
  for (const a of addedE) for (const e of existingE) { const sa = sig(a.name), se = sig(e.name); if ([...sa].some((w) => se.has(w))) problems.push(`possible duplicate ensemble: new [${a.id}] "${a.name}" vs existing [${e.id}] "${e.name}"`); }
}
flag("new tag added to vocabulary", q(`SELECT name, category FROM tag WHERE id > ${maxTag}`), (r) => `${r.name} (${r.category})`);
flag("credit role not appropriate for node kind", q(`SELECT c.id, c.role, n.kind FROM credit c JOIN node n ON n.id = c.node_id JOIN role r ON r.name = c.role WHERE c.node_id > ${maxNode} AND r.applies_to <> 'any' AND r.applies_to <> n.kind AND NOT (r.applies_to = 'rec' AND n.kind = 'span')`), (r) => `credit ${r.id} role ${r.role} on ${r.kind}`);
if (!problems.length) console.log("  none found by automated checks");
for (const p of problems) console.log(`  - ${p}`);

// TSV coverage
try {
  const lines = readFileSync(tsvPath, "utf8").trim().split("\n");
  const cols = lines[0].split("\t");
  const iPid = cols.indexOf("persistentId"), iName = cols.indexOf("name"), iGroup = cols.indexOf("group");
  const imported = new Set(q(`SELECT source_id FROM media WHERE ${newNode}`).map((r) => r.source_id));
  const preexisting = new Set(q(`SELECT source_id FROM media WHERE id <= ${maxNode}`).map((r) => r.source_id));
  const skipped = lines.slice(1).map((l) => l.split("\t")).filter((c) => !imported.has(c[iPid]) && !preexisting.has(c[iPid]));
  console.log(`\n== TSV coverage: ${lines.length - 1} tracks, ${imported.size} imported, ${skipped.length} not imported ==`);
  for (const c of skipped) console.log(`  skipped: [${c[iGroup]}] ${c[iName]}`);
} catch (e) {
  console.log(`(tsv coverage skipped: ${(e as Error).message})`);
}
db.close();
