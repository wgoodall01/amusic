/**
 * Showcase queries against data/amusic.sqlite.
 * Usage: bun scripts/query.ts [db] [section] [args]
 *   sections: works | recs <comp title> | spans <rec title> | search [kind] <query> | tree <title> | person <name> | why <title> | all
 */
import { AmusicDb } from "../src/db/db.ts";
import { search } from "../src/db/search.ts";

const dbPath = process.argv[2] ?? "data/amusic.sqlite";
const section = process.argv[3] ?? "all";
const arg = process.argv.slice(4).join(" ");
const db = new AmusicDb(dbPath);
const q = <T>(sql: string, ...params: (string | number)[]) => db.db.query<T, (string | number)[]>(sql).all(...params);

const fmtS = (s: number | null) => (s == null ? "  ?:??" : `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}`.padStart(6));

function creditsOf(nodeId: number, roles?: string[]): string {
  const rows = q<{ role: string; name: string; detail: string | null }>(
    `SELECT c.role, COALESCE(p.name, e.name) AS name, c.detail
     FROM credit c LEFT JOIN person p ON p.id = c.person_id LEFT JOIN ensemble e ON e.id = c.ensemble_id
     WHERE c.node_id = ? ORDER BY c.position`,
    nodeId,
  );
  return rows
    .filter((r) => !roles || roles.includes(r.role))
    .map((r) => `${r.name}${r.detail ? ` (${r.detail})` : ""}${roles ? "" : ` [${r.role}]`}`)
    .join(", ");
}

function tagsOf(nodeId: number, onlyAsserted = false): string {
  return q<{ tag: string; value: string | number | null; depth: number }>(
    `SELECT tag, value, depth FROM node_tag_named WHERE node_id = ? ${onlyAsserted ? "AND depth = 0" : ""} ORDER BY depth, category, tag`,
    nodeId,
  )
    .map((t) => `${t.depth ? "·" : ""}${t.tag}${t.value !== null ? `=${t.value}` : ""}`)
    .join(" ");
}

function label(id: number): string {
  const n = q<{ kind: string }>("SELECT kind FROM node WHERE id = ?", id)[0];
  switch (n?.kind) {
    case "comp":
      return q<{ path: string }>("SELECT path FROM comp_path WHERE id = ?", id)[0]?.path ?? `comp#${id}`;
    case "rec": {
      const r = q<{ title: string | null }>("SELECT title FROM rec WHERE id = ?", id)[0];
      const works = q<{ title: string }>("SELECT DISTINCT w.title FROM rec_comp rc JOIN work w ON w.id = rc.comp_id WHERE rc.rec_id = ?", id).map((w) => w.title).join(" + ");
      return `${works || "(no comp)"} — ${r.title ?? creditsOf(id, ["performer", "conductor", "ensemble", "singer", "soloist"])}`;
    }
    case "span": {
      const s = q<{ rec_id: number; title: string | null; path: string | null }>(
        "SELECT s.rec_id, s.title, cp.path FROM span s LEFT JOIN comp_path cp ON cp.id = s.comp_id WHERE s.id = ?",
        id,
      )[0];
      return `${s.path ?? s.title ?? "(untitled span)"} — ${q<{ title: string | null }>("SELECT title FROM rec WHERE id = ?", s.rec_id)[0]?.title ?? "rec#" + s.rec_id}`;
    }
    case "person":
      return q<{ name: string }>("SELECT name FROM person WHERE id = ?", id)[0].name;
    case "ensemble":
      return q<{ name: string }>("SELECT name FROM ensemble WHERE id = ?", id)[0].name;
    case "release":
      return `release: ${q<{ title: string }>("SELECT title FROM release WHERE id = ?", id)[0].title}`;
    default:
      return `${n?.kind}#${id}`;
  }
}

function works() {
  console.log("== Works, with composer, recordings (of the work or any part of it), and part count ==");
  const rows = q<{ id: number; title: string; composers: string | null; recs: number; parts: number }>(`
    SELECT w.id, w.title,
      (SELECT group_concat(p.name, ' / ') FROM credit c JOIN person p ON p.id = c.person_id WHERE c.node_id = w.id AND c.role = 'composer') AS composers,
      (SELECT COUNT(*) FROM rec_comp rc WHERE rc.comp_id = w.id) AS recs,
      (SELECT COUNT(*) - 1 FROM comp_ancestor WHERE ancestor_id = w.id) AS parts
    FROM work w ORDER BY recs DESC, w.title`);
  for (const r of rows) console.log(`${String(r.recs).padStart(3)} recs  ${String(r.parts).padStart(3)} parts  ${r.title}  — ${r.composers ?? "(traditional)"}`);
}

function recs(title: string) {
  const comp = q<{ id: number; path: string }>("SELECT id, path FROM comp_path WHERE path LIKE ? ORDER BY depth, path", `%${title}%`)[0];
  if (!comp) return console.log(`no comp matching ${title}`);
  console.log(`== Recordings of "${comp.path}" (and of its parts) ==`);
  const rows = q<{ rec_id: number; title: string | null; length_s: number | null; spans: number; files: number; relation: string; n: number }>(
    `SELECT r.id AS rec_id, r.title, d.length_s, d.spans, d.files,
            (SELECT group_concat(DISTINCT relation) FROM span_for_comp sf WHERE sf.comp_id = ? AND sf.rec_id = r.id) AS relation,
            (SELECT COUNT(*) FROM span_for_comp sf WHERE sf.comp_id = ? AND sf.rec_id = r.id) AS n
     FROM (SELECT DISTINCT rec_id FROM span_for_comp WHERE comp_id = ?) rc JOIN rec r ON r.id = rc.rec_id LEFT JOIN rec_duration d ON d.rec_id = r.id
     ORDER BY r.id`,
    comp.id, comp.id, comp.id,
  );
  for (const r of rows) {
    console.log(`\n${fmtS(r.length_s)}  ${r.title ?? "(untitled rec)"}   [${r.n} span${r.n === 1 ? "" : "s"} ${r.relation}; rec has ${r.spans} spans in ${r.files} file${r.files === 1 ? "" : "s"}]`);
    console.log(`        ${creditsOf(r.rec_id)}`);
    console.log(`        tags: ${tagsOf(r.rec_id, true)}`);
  }
}

function spans(recTitle: string) {
  const rec = q<{ id: number; title: string }>("SELECT id, title FROM rec WHERE title LIKE ? LIMIT 1", `%${recTitle}%`)[0];
  if (!rec) return console.log(`no rec matching ${recTitle}`);
  console.log(`== Spans of "${rec.title}" ==   rec tags: ${tagsOf(rec.id, true)}`);
  const rows = q<{ position: number; media_id: number; start_s: number; end_s: number; length_s: number; to_media_end: number; path: string | null; title: string | null; src: string; tags: string | null }>(
    `SELECT si.position, si.media_id, si.start_s, si.end_s, si.length_s, si.to_media_end, cp.path, si.title, m.source_title AS src,
            (SELECT group_concat(t.name, ' ') FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = si.id) AS tags
     FROM span_interval si JOIN media m ON m.id = si.media_id LEFT JOIN comp_path cp ON cp.id = si.comp_id
     WHERE si.rec_id = ? ORDER BY si.position`,
    rec.id,
  );
  let lastMedia = -1;
  for (const r of rows) {
    if (r.media_id !== lastMedia) console.log(`  media ${r.media_id}  «${r.src}»`);
    lastMedia = r.media_id;
    console.log(`    ${String(r.position).padStart(3)}. ${fmtS(r.start_s)} → ${r.to_media_end ? "  end " : fmtS(r.end_s)}  (${fmtS(r.length_s).trim()})  ${r.path ?? r.title ?? "—"}${r.tags ? `  {${r.tags}}` : ""}`);
  }
}

function doSearch(query: string, kind?: string) {
  const hits = search(db, query, kind as any);
  console.log(`== search "${query}"${kind ? ` (${kind})` : ""}: ${hits.length} hits ==`);
  for (const h of hits.slice(0, 40)) console.log(`  ${h.kind.padEnd(8)} ${label(h.id)}`);
  if (hits.length > 40) console.log(`  … ${hits.length - 40} more`);
}

function tree(title: string) {
  const root = q<{ id: number; title: string }>("SELECT id, title FROM comp WHERE title LIKE ? ORDER BY parent_id IS NOT NULL, id LIMIT 1", `%${title}%`)[0];
  if (!root) return console.log(`no comp matching ${title}`);
  console.log(`== Comp tree for "${root.title}" (· = implied tag) ==`);
  const walk = (id: number, depth: number) => {
    const c = q<{ title: string; position: number | null }>("SELECT title, position FROM comp WHERE id = ?", id)[0];
    const n = q<{ n: number }>("SELECT COUNT(*) AS n FROM span WHERE comp_id = ?", id)[0].n;
    console.log(`${"  ".repeat(depth)}${c.position ? `${c.position}. ` : ""}${c.title}${n ? `  (${n} span${n === 1 ? "" : "s"})` : ""}   {${tagsOf(id)}}`);
    for (const k of q<{ id: number }>("SELECT id FROM comp WHERE parent_id = ? ORDER BY position", id)) walk(k.id, depth + 1);
  };
  walk(root.id, 0);
}

function person(name: string) {
  const p = q<{ id: number; name: string }>("SELECT id, name FROM person WHERE name LIKE ? OR id IN (SELECT node_id FROM alias WHERE name LIKE ?) LIMIT 1", `%${name}%`, `%${name}%`)[0];
  if (!p) return console.log(`no person matching ${name}`);
  console.log(`== ${p.name} ==   tags: ${tagsOf(p.id)}`);
  const rows = q<{ role: string; kind: string; node_id: number; detail: string | null }>(
    "SELECT c.role, n.kind, c.node_id, c.detail FROM credit c JOIN node n ON n.id = c.node_id WHERE c.person_id = ? ORDER BY c.role, n.kind, c.node_id",
    p.id,
  );
  let last = "";
  for (const r of rows) {
    if (r.role !== last) console.log(`  as ${r.role}:`);
    last = r.role;
    console.log(`     ${r.kind.padEnd(5)} ${label(r.node_id)}${r.detail ? `  (${r.detail})` : ""}`);
  }
  const ens = q<{ name: string; detail: string | null }>("SELECT e.name, m.detail FROM ensemble_member m JOIN ensemble e ON e.id = m.ensemble_id WHERE m.person_id = ?", p.id);
  if (ens.length) console.log(`  member of: ${ens.map((e) => `${e.name}${e.detail ? ` (${e.detail})` : ""}`).join(", ")}`);
}

function why(title: string) {
  const c = q<{ id: number; path: string }>("SELECT id, path FROM comp_path WHERE path LIKE ? ORDER BY depth LIMIT 1", `%${title}%`)[0];
  if (!c) return console.log(`no comp matching ${title}`);
  console.log(`== Effective tags of "${c.path}" and where they come from ==`);
  for (const t of q<{ tag: string; category: string; value: string | number | null; depth: number; via: string | null }>(
    "SELECT tag, category, value, depth, via FROM node_tag_named WHERE node_id = ? ORDER BY depth, category, tag",
    c.id,
  )) {
    console.log(`  ${t.category.padEnd(16)} ${(t.tag + (t.value !== null ? `=${t.value}` : "")).padEnd(28)} ${t.depth === 0 ? "asserted" : `implied by ${t.via} (depth ${t.depth})`}`);
  }
}

switch (section) {
  case "works": works(); break;
  case "recs": recs(arg); break;
  case "spans": spans(arg); break;
  case "search": { const kinds = ["comp", "rec", "span", "person", "ensemble", "release"]; const [kind, ...rest] = kinds.includes(process.argv[4]) ? [process.argv[4], ...process.argv.slice(5)] : [undefined, ...process.argv.slice(4)]; doSearch(rest.join(" "), kind); break; }
  case "tree": tree(arg); break;
  case "person": person(arg); break;
  case "why": why(arg); break;
  default:
    works();
    console.log(); recs("Kreisleriana");
    console.log(); recs("Libera me (fuga)");
    console.log(); spans("Karajan / Berlin");
    console.log(); spans("Kremer");
    console.log(); doSearch("chamber_music", "comp");
    console.log(); doSearch("mode=minor composed>=1800", "comp");
    console.log(); doSearch("requiem", "comp");
    console.log(); doSearch("jazz cover", "rec");
    console.log(); doSearch("period_instruments", "rec");
    console.log(); doSearch("boundary_estimated", "span");
    console.log(); doSearch("pianist conductor", "person");
    console.log(); tree("Symphony No. 5");
    console.log(); why("Emperor");
    console.log(); person("Schnittke");
}
db.close();
