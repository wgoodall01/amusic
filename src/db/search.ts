/**
 * Search.
 *
 *   search(db, "wagner solti")            recordings of Wagner conducted by Solti
 *   search(db, "string_quartet mode=minor -incomplete")
 *   search(db, "composed>=1800 concerto", "comp")
 *
 * Terms:
 *   handle          the handle (or alias, or id) of a thing. If it is a tag, the result
 *                   must be tagged with it (implications included). Otherwise
 *                   the result must be linked to it, or be it / be part of it.
 *   key=value       a property (also < > <= >= !=; numeric when the key is numeric)
 *   -term           negation
 *
 * One rule decides what "the result has" means: a thing knows about itself,
 * the work it belongs to, the recording it is part of, and the music it
 * performs (the `knows_about` CTE in queries.ts).
 * So a recording of Walküre is linked to Wagner through its spans' comps,
 * and a movement is tagged `symphony` through its work.
 */
import type { AmusicDb, NodeKind } from "./db.ts";
import { withPrelude } from "./queries.ts";
import { PROPERTY_DEFS } from "../seed/vocabulary.ts";

const NUMERIC_KEYS = new Set(PROPERTY_DEFS.filter(([, vt]) => vt !== "text").map(([k]) => k));

export type Clause =
  | { kind: "thing"; handle: string; negate: boolean }
  | { kind: "property"; key: string; op: "=" | "!=" | "<" | ">" | "<=" | ">="; value: string; negate: boolean };

export function parseSearch(query: string): Clause[] {
  const tokens = query.match(/-?(?:[^\s"=<>!]+(?:<=|>=|!=|=|<|>)"[^"]*"|"[^"]*"|[^\s]+)/g) ?? [];
  return tokens.map((raw) => {
    let tok = raw;
    let negate = false;
    if (tok.startsWith("-")) {
      negate = true;
      tok = tok.slice(1);
    }
    tok = tok.replace(/^"|"$/g, "");
    const m = tok.match(/^([^=<>!]+)(<=|>=|!=|=|<|>)(.*)$/);
    if (!m) return { kind: "thing", handle: tok, negate };
    return { kind: "property", key: m[1].trim(), op: m[2] as any, value: m[3].replace(/^"|"$/g, "").trim(), negate };
  });
}

const DEFAULT_KINDS: NodeKind[] = ["comp", "rec", "person", "group"];

export function buildSearchSql(db: AmusicDb, clauses: Clause[], kind?: NodeKind): { sql: string; params: (string | number)[] } {
  const params: (string | number)[] = [];
  const where: string[] = [];
  if (kind) {
    where.push("n.kind = ?");
    params.push(kind);
  } else {
    where.push(`n.kind IN (${DEFAULT_KINDS.map(() => "?").join(",")})`);
    params.push(...DEFAULT_KINDS);
  }
  for (const c of clauses) {
    let cond: string;
    if (c.kind === "thing") {
      const target = db.resolve(c.handle);
      if (!target) throw new Error(`unknown handle: ${c.handle}`);
      if (target.kind === "tag") {
        cond = "EXISTS (SELECT 1 FROM node_tag nt WHERE nt.node_id = n.id AND nt.tag_id = ?)";
        params.push(target.id);
      } else {
        cond = `(EXISTS (SELECT 1 FROM knows_about k WHERE k.node_id = n.id AND k.about_id = ?)
              OR EXISTS (SELECT 1 FROM node_link nl WHERE nl.node_id = n.id AND nl.other_id = ?))`;
        params.push(target.id, target.id);
      }
    } else {
      const numeric = NUMERIC_KEYS.has(c.key) || (/^-?\d+(\.\d+)?$/.test(c.value) && c.op !== "=" && c.op !== "!=");
      const lhs = numeric ? "CAST(np.value AS REAL)" : "np.value";
      const rhs = numeric ? "CAST(? AS REAL)" : "?";
      const op = c.op === "=" ? (numeric ? "=" : "= ") : c.op;
      cond = `EXISTS (SELECT 1 FROM node_property np WHERE np.node_id = n.id AND np.key = ? AND ${lhs} ${op} ${rhs}${numeric ? "" : " COLLATE NOCASE"})`;
      params.push(c.key, numeric ? Number(c.value) : c.value);
    }
    where.push(`${c.negate ? "NOT " : ""}${cond}`);
  }
  return { sql: withPrelude(`SELECT n.id, n.kind, (SELECT handle FROM handle WHERE id = n.id ORDER BY rowid LIMIT 1) AS handle, n.name FROM node_v n WHERE ${where.join(" AND ")} ORDER BY n.kind, n.name`), params };
}

export function search(db: AmusicDb, query: string, kind?: NodeKind): { id: string; kind: NodeKind; handle: string | null; name: string }[] {
  const { sql, params } = buildSearchSql(db, parseSearch(query), kind);
  return db.db.query<{ id: string; kind: NodeKind; handle: string | null; name: string }, (string | number)[]>(sql).all(...params);
}
