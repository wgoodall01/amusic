/**
 * Tag-expression search over nodes.
 *
 *   search(db, "string_quartet mode=minor -incomplete", "comp")
 *
 * Tokens:
 *   tag            node must (effectively) have the tag
 *   -tag           node must not have the tag
 *   tag=value      tag with exactly this value
 *   tag>value  tag<value  tag>=value  tag<=value   numeric/text comparison
 *   tag=*          tag present with any value (same as bare `tag`)
 *
 * "Effectively" means through implications (node_tag view), so `chamber_music`
 * matches a string quartet that was only tagged `string_quartet`.
 *
 * Tag inheritance down the comp/rec tree is NOT applied here on purpose: a
 * movement in E minor inside a G major symphony should not match key=G. If you
 * want "movements of works tagged X", join comp_ancestor explicitly.
 */
import type { AmusicDb, NodeKind } from "./db.ts";
import { coerceValue, normalizeTagName } from "./db.ts";

export interface SearchClause {
  tag: string;
  negate: boolean;
  op?: "=" | "<" | ">" | "<=" | ">=";
  value?: string | number;
}

export function parseSearch(query: string): SearchClause[] {
  const tokens = query.match(/-?"[^"]*"|-?[^\s]+/g) ?? [];
  return tokens.map((raw) => {
    let tok = raw;
    let negate = false;
    if (tok.startsWith("-")) {
      negate = true;
      tok = tok.slice(1);
    }
    const m = tok.match(/^([^=<>]+)(<=|>=|=|<|>)(.*)$/);
    if (!m) return { tag: normalizeTagName(tok), negate };
    const [, name, op, rawVal] = m;
    const val = rawVal.replace(/^"|"$/g, "");
    if (val === "*" || val === "") return { tag: normalizeTagName(name), negate };
    return { tag: normalizeTagName(name), negate, op: op as SearchClause["op"], value: coerceValue(val)! };
  });
}

export function buildSearchSql(db: AmusicDb, clauses: SearchClause[], kind?: NodeKind): { sql: string; params: (string | number)[] } {
  const params: (string | number)[] = [];
  const where: string[] = [];
  if (kind) {
    where.push("n.kind = ?");
    params.push(kind);
  }
  for (const c of clauses) {
    const tag = db.requireTag(c.tag);
    let cond = "nt.node_id = n.id AND nt.tag_id = ?";
    params.push(tag.id);
    if (c.op !== undefined && c.value !== undefined) {
      cond += ` AND nt.value ${c.op} ?`;
      params.push(c.value);
    }
    where.push(`${c.negate ? "NOT " : ""}EXISTS (SELECT 1 FROM node_tag nt WHERE ${cond})`);
  }
  const sql = `SELECT n.id, n.kind FROM node n${where.length ? " WHERE " + where.join(" AND ") : ""} ORDER BY n.id`;
  return { sql, params };
}

export function search(db: AmusicDb, query: string, kind?: NodeKind): { id: number; kind: NodeKind }[] {
  const { sql, params } = buildSearchSql(db, parseSearch(query), kind);
  return db.db.query<{ id: number; kind: NodeKind }, (string | number)[]>(sql).all(...params);
}
