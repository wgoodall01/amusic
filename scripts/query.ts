/**
 * Showcase queries against data/amusic.sqlite.
 * Usage: bun scripts/query.ts [db] [section] [args]
 *   sections: works | recs <comp handle or title> | spans <rec title> | search [kind] <query> | tree <title> | thing <handle> | why <handle> | all
 */
import { AmusicDb } from "../src/db/db.ts";
import { search } from "../src/db/search.ts";
import { withPrelude } from "../src/db/queries.ts";
import { LINK_TYPES } from "../src/seed/vocabulary.ts";

const INVERSE = new Map(LINK_TYPES.map(([name, , , , inverse]) => [name, inverse]));

const dbPath = process.argv[2] ?? "data/amusic.sqlite";
const section = process.argv[3] ?? "all";
const arg = process.argv.slice(4).join(" ");
const db = new AmusicDb(dbPath);
const q = <T = any>(sql: string, ...params: (string | number)[]) => db.db.query<T, (string | number)[]>(withPrelude(sql)).all(...params);

const fmtS = (s: number | null) => (s == null ? "  ?:??" : `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}`.padStart(6));

/** Outgoing links of a thing, as "Name [type: label]". */
function linksOf(nodeId: string, types?: string[]): string {
  return q<{ type: string; name: string; label: string | null }>(
    `SELECT l.type, n.name, l.label FROM link l JOIN node_v n ON n.id = l.to_id WHERE l.on_id = ? ORDER BY l.type, l.sort_order`, nodeId,
  )
    .filter((l) => !types || types.includes(l.type))
    .map((l) => `${l.name}${types ? (l.label ? ` (${l.label})` : "") : ` [${l.type}${l.label ? `: ${l.label}` : ""}]`}`)
    .join(", ");
}

function tagsOf(nodeId: string, own = false): string {
  const tags = q<{ tag: string; inherited: number; depth: number }>(
    `SELECT (SELECT handle FROM handle WHERE id = t.id ORDER BY rowid LIMIT 1) AS tag, nt.inherited, nt.depth FROM node_tag nt JOIN tag t ON t.id = nt.tag_id WHERE nt.node_id = ? ${own ? "AND nt.inherited = 0 AND nt.depth = 0" : ""} ORDER BY nt.inherited, nt.depth, t.category, t.name`, nodeId,
  ).map((t) => `${t.inherited ? "↑" : ""}${t.depth ? "·" : ""}${t.tag}`);
  const props = q<{ key: string; value: string; inherited: number }>(
    `SELECT key, value, inherited FROM node_property WHERE node_id = ? ${own ? "AND inherited = 0" : ""} ORDER BY inherited, key`, nodeId,
  ).map((p) => `${p.inherited ? "↑" : ""}${p.key}=${p.value}`);
  return [...tags, ...props].join(" ");
}

function label(id: string): string {
  const n = db.getNode(id);
  switch (n?.kind) {
    case "comp":
      return q<{ path: string }>("SELECT path FROM comp_path WHERE id = ?", id)[0]?.path ?? n.name;
    case "rec": {
      const works = q<{ name: string }>("SELECT DISTINCT w.name FROM rec_comp rc JOIN comp w ON w.id = rc.comp_id AND w.parent_id IS NULL WHERE rc.rec_id = ?", id).map((w) => w.name).join(" + ");
      return `${works || "(no comp)"} — ${n.name}`;
    }
    case "span": {
      const s = q<{ rec: string; name: string }>("SELECT r.name AS rec, si.name FROM span_interval si JOIN rec r ON r.id = si.rec_id WHERE si.id = ?", id)[0];
      return `${s?.name ?? n.name} — ${s?.rec ?? "?"}`;
    }
    default:
      return n ? `${n.name}${n.handle ? ` (${n.handle})` : ""}` : id;
  }
}

function works() {
  console.log("== Works: composer, recordings (of the work or any part), parts ==");
  for (const r of q<{ id: string; name: string; handle: string | null; recs: number; parts: number }>(`
    SELECT w.id, w.name, (SELECT handle FROM handle WHERE id = w.id ORDER BY rowid LIMIT 1) AS handle,
      (SELECT COUNT(*) FROM rec_comp rc WHERE rc.comp_id = w.id) AS recs,
      (SELECT COUNT(*) - 1 FROM comp_ancestor WHERE ancestor_id = w.id) AS parts
    FROM comp w WHERE w.parent_id IS NULL ORDER BY recs DESC, w.name`)) {
    console.log(`${String(r.recs).padStart(3)} recs ${String(r.parts).padStart(3)} parts  ${r.name}  — ${linksOf(r.id, ["composed_by"]) || "(traditional)"}${r.handle ? `   [${r.handle}]` : ""}`);
  }
}

function recs(term: string) {
  const r = db.resolve(term);
  const comp = (r?.kind === "comp" ? r : undefined) ?? q<{ id: string }>("SELECT id FROM comp_path WHERE path LIKE ? ORDER BY depth, path", `%${term}%`)[0];
  if (!comp) return console.log(`no comp matching ${term}`);
  const path = q<{ path: string }>("SELECT path FROM comp_path WHERE id = ?", comp.id)[0].path;
  console.log(`== Recordings of "${path}" (and of its parts) ==`);
  for (const r of q<{ rec_id: string; name: string; length_s: number | null; spans: number; files: number; relation: string; n: number }>(
    `SELECT r.id AS rec_id, n.name, d.length_s, d.spans, d.files,
            (SELECT group_concat(DISTINCT relation) FROM span_for_comp sf WHERE sf.comp_id = ? AND sf.rec_id = r.id) AS relation,
            (SELECT COUNT(*) FROM span_for_comp sf WHERE sf.comp_id = ? AND sf.rec_id = r.id) AS n
     FROM (SELECT DISTINCT rec_id FROM span_for_comp WHERE comp_id = ?) rc JOIN rec r ON r.id = rc.rec_id JOIN rec n ON n.id = r.id LEFT JOIN rec_duration d ON d.rec_id = r.id
     ORDER BY n.name`, comp.id, comp.id, comp.id,
  )) {
    console.log(`\n${fmtS(r.length_s)}  ${r.name}   [${r.n} span${r.n === 1 ? "" : "s"} ${r.relation}; rec has ${r.spans} spans in ${r.files} file${r.files === 1 ? "" : "s"}]`);
    console.log(`        ${linksOf(r.rec_id)}`);
    console.log(`        ${tagsOf(r.rec_id, true)}`);
  }
}

function spans(recTitle: string) {
  const rec = q<{ id: string; name: string }>("SELECT id, name FROM rec WHERE name LIKE ? LIMIT 1", `%${recTitle}%`)[0];
  if (!rec) return console.log(`no rec matching ${recTitle}`);
  console.log(`== Spans of "${rec.name}" ==   ${tagsOf(rec.id, true)}`);
  let lastMedia = "";
  let i = 0;
  for (const r of q<{ sort_order: string; media_id: string; start_s: number; end_s: number; length_s: number; to_media_end: number; path: string | null; name: string; src: string; own: string | null }>(
    `SELECT si.sort_order, si.media_id, si.start_s, si.end_s, si.length_s, si.to_media_end, cp.path, si.name, mn.name AS src,
            (SELECT group_concat(h.handle, ' ') FROM tagging g JOIN handle h ON h.id = g.tag_id WHERE g.node_id = si.id) AS own
     FROM span_interval si JOIN media mn ON mn.id = si.media_id LEFT JOIN comp_path cp ON cp.id = si.comp_id WHERE si.rec_id = ? ORDER BY si.sort_order`, rec.id,
  )) {
    if (r.media_id !== lastMedia) console.log(`  ${r.media_id}  «${r.src}»`);
    lastMedia = r.media_id;
    console.log(`    ${String(++i).padStart(3)}. ${fmtS(r.start_s)} → ${r.to_media_end ? "  end " : fmtS(r.end_s)}  (${fmtS(r.length_s).trim()})  ${r.path ?? r.name}  [${r.sort_order}]${r.own ? `  {${r.own}}` : ""}`);
  }
}

function doSearch(query: string, kind?: string) {
  const hits = search(db, query, kind as any);
  console.log(`== search "${query}"${kind ? ` (${kind})` : ""}: ${hits.length} hits ==`);
  for (const h of hits.slice(0, 40)) console.log(`  ${h.kind.padEnd(7)} ${label(h.id)}`);
  if (hits.length > 40) console.log(`  … ${hits.length - 40} more`);
}

function tree(term: string) {
  const r = db.resolve(term);
  const root = (r?.kind === "comp" ? r : undefined) ?? q<{ id: string }>("SELECT id FROM comp WHERE name LIKE ? ORDER BY parent_id IS NOT NULL LIMIT 1", `%${term}%`)[0];
  if (!root) return console.log(`no comp matching ${term}`);
  console.log(`== Comp tree (↑ inherited, · implied) ==`);
  const walk = (id: string, depth: number) => {
    const c = q<{ name: string }>("SELECT name FROM comp WHERE id = ?", id)[0];
    const n = q<{ n: number }>("SELECT COUNT(*) AS n FROM span WHERE comp_id = ?", id)[0].n;
    console.log(`${"  ".repeat(depth)}${c.name}${n ? `  (${n} span${n === 1 ? "" : "s"})` : ""}   {${tagsOf(id)}}`);
    for (const k of q<{ id: string }>("SELECT id FROM comp WHERE parent_id = ? ORDER BY sort_order", id)) walk(k.id, depth + 1);
  };
  walk(root.id, 0);
}

function thing(term: string) {
  const n = db.resolve(term);
  if (!n) return console.log(`nothing matches ${term}`);
  console.log(`== ${n.name} (${n.kind}, ${n.id}${n.handle ? `, handle ${n.handle}` : ""}) ==   ${tagsOf(n.id)}`);
  const out = q<{ type: string; label: string | null; other: string }>("SELECT type, label, to_id AS other FROM link WHERE on_id = ? ORDER BY type, sort_order", n.id);
  const inn = q<{ type: string; label: string | null; other: string }>("SELECT type, label, on_id AS other FROM link WHERE to_id = ? ORDER BY type", n.id);
  for (const l of out) console.log(`  ${l.type} → ${label(l.other)}${l.label ? `  (${l.label})` : ""}`);
  for (const l of inn) console.log(`  ${INVERSE.get(l.type) ?? "← " + l.type}: ${label(l.other)}${l.label ? `  (${l.label})` : ""}`);
}

function why(term: string) {
  const n = db.resolve(term) ?? (() => { const c = q<{ id: string }>("SELECT id FROM comp WHERE name LIKE ? ORDER BY parent_id IS NOT NULL LIMIT 1", `%${term}%`)[0]; return c ? db.getNode(c.id) : undefined; })();
  if (!n) return console.log(`nothing matches ${term}`);
  console.log(`== Effective tags and properties of "${n.name}" and where they come from ==`);
  for (const t of q<{ tag: string; category: string; depth: number; inherited: number; via: string | null }>("SELECT t.name AS tag, t.category, nt.depth, nt.inherited, (SELECT name FROM tag WHERE id = nt.via_id) AS via FROM node_tag nt JOIN tag t ON t.id = nt.tag_id WHERE nt.node_id = ? ORDER BY nt.inherited, nt.depth, t.category, t.name", n.id))
    console.log(`  ${t.category.padEnd(16)} ${t.tag.padEnd(24)} ${t.inherited ? "inherited, " : ""}${t.depth === 0 ? "asserted" : `implied by ${t.via}`}`);
  for (const p of q<{ key: string; value: string; inherited: number; from_id: string }>("SELECT key, value, inherited, from_id FROM node_property WHERE node_id = ? ORDER BY inherited, key", n.id))
    console.log(`  ${"property".padEnd(16)} ${(p.key + "=" + p.value).padEnd(24)} ${p.inherited ? `inherited from ${db.getNode(p.from_id)?.name}` : "own"}`);
}

switch (section) {
  case "works": works(); break;
  case "recs": recs(arg); break;
  case "spans": spans(arg); break;
  case "search": { const kinds = ["comp", "rec", "span", "person", "group", "media", "tag"]; const [kind, ...rest] = kinds.includes(process.argv[4]) ? [process.argv[4], ...process.argv.slice(5)] : [undefined, ...process.argv.slice(4)]; doSearch(rest.join(" "), kind); break; }
  case "tree": tree(arg); break;
  case "thing": thing(arg); break;
  case "why": why(arg); break;
  default:
    works();
    console.log(); recs("Kreisleriana");
    console.log(); recs("Silentium");
    console.log(); spans("Karajan / Berlin");
    console.log(); doSearch("mahler");
    
    console.log(); doSearch("chamber_music", "comp");
    console.log(); doSearch('key="C minor" composed>=1800', "comp");
    console.log(); doSearch("requiem", "comp");
    console.log(); doSearch("jazz cover", "rec");
    console.log(); doSearch("period_instruments", "rec");
    console.log(); doSearch("boundary_estimated", "span");
    console.log(); doSearch("pianist conductor", "person");
    console.log(); tree("Symphony No. 5");
    console.log(); why("Emperor");
    console.log(); thing("schnittke");
    console.log(); thing("peterson");
}
db.close();
