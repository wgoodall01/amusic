/**
 * Typed layer over bun:sqlite for the amusic schema: things, links, tags, properties.
 */
import { Database } from "bun:sqlite";
import { generateNKeysBetween } from "fractional-indexing";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export type NodeKind = "comp" | "rec" | "span" | "media" | "person" | "group" | "tag";

const SCHEMA_PATH = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "schema.sql");

/** Every id is `<3-letter prefix>_<12 base-36 chars>`. */
const PREFIX: Record<NodeKind | "link", string> = { comp: "cmp", rec: "rec", span: "spn", media: "med", person: "psn", group: "grp", tag: "tag", link: "lnk" };
const TABLE: Record<NodeKind, string> = { comp: "comp", rec: "rec", span: "span", media: "media", person: "person", group: "grp", tag: "tag" };
const ALPHABET = "abcdefghijklmnopqrstuvwxyz0123456789";

export function newId(kind: NodeKind | "link"): string {
  const bytes = new Uint8Array(12);
  crypto.getRandomValues(bytes);
  let s = "";
  for (const b of bytes) s += ALPHABET[b % ALPHABET.length];
  return `${PREFIX[kind]}_${s}`;
}

const ID_RE = /^(cmp|rec|spn|med|psn|grp|tag|lnk)_[a-z0-9]{12}$/;

export function isId(s: string): boolean {
  return ID_RE.test(s);
}

export function kindOf(id: string): NodeKind | "link" | undefined {
  if (!isId(id)) return undefined;
  const p = id.slice(0, 3);
  return (Object.keys(PREFIX) as (NodeKind | "link")[]).find((k) => PREFIX[k] === p);
}

/** Handles are lower_snake_case, unique across all things. */
export function normalizeHandle(raw: string): string {
  const s = raw
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/&/g, " and ")
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "");
  if (!/^[a-z0-9]/.test(s)) throw new Error(`cannot make a handle from ${JSON.stringify(raw)}`);
  return s;
}

/** A seed token is either a tag handle ("symphony") or a property ("key=E minor"). */
export type Token = { kind: "tag"; handle: string } | { kind: "property"; key: string; value: string };

export function parseToken(token: string): Token {
  const eq = token.indexOf("=");
  if (eq < 0) return { kind: "tag", handle: normalizeHandle(token) };
  return { kind: "property", key: normalizeHandle(token.slice(0, eq)), value: token.slice(eq + 1).trim() };
}

export interface SpanInput {
  mediaId: string;
  startSample?: number;
  endSample?: number | null;
  compId?: string | null;
  name?: string | null;    // needed for comp-less spans ("Applause"); otherwise the comp's name serves
  description?: string | null;
  tokens?: string[];       // tags and properties for the span itself
}

/** n fractional-indexing keys in order, for a fresh list. */
export function sortKeys(n: number): string[] {
  return generateNKeysBetween(null, null, n);
}

export interface NodeRow {
  id: string;
  kind: NodeKind;
  name: string | null;     // NULL only for spans that take their comp's name
  description: string | null;
  handle: string | null;   // its first handle, if any
}

export class AmusicDb {
  readonly db: Database;

  constructor(path: string) {
    this.db = new Database(path, { create: true, strict: true });
    this.db.exec(readFileSync(SCHEMA_PATH, "utf8"));
  }

  close() {
    this.db.close();
  }

  transaction<T>(fn: () => T): T {
    return this.db.transaction(fn)();
  }

  // ---- things -------------------------------------------------------------

  private static readonly NODE_SQL = "SELECT n.id, n.kind, n.name, n.description, (SELECT handle FROM handle WHERE id = n.id ORDER BY rowid LIMIT 1) AS handle FROM node_v n";

  getNode(id: string): NodeRow | undefined {
    return this.db.query<NodeRow, [string]>(`${AmusicDb.NODE_SQL} WHERE n.id = ?`).get(id) ?? undefined;
  }

  /** Resolve a term: id, then handle (normalised, so "Mahler" works). */
  resolve(term: string): NodeRow | undefined {
    const t = term.trim();
    if (isId(t)) return this.getNode(t);
    let h: string;
    try {
      h = normalizeHandle(t);
    } catch {
      return undefined;
    }
    const id = this.db.query<{ id: string }, [string]>("SELECT id FROM handle WHERE handle = ?").get(h)?.id;
    return id ? this.getNode(id) : undefined;
  }

  require(term: string, kind?: NodeKind): NodeRow {
    const n = this.resolve(term);
    if (!n) throw new Error(`unknown handle: ${term}`);
    if (kind && n.kind !== kind) throw new Error(`${term} is a ${n.kind}, expected ${kind}`);
    return n;
  }

  /** Give a thing a handle. A thing may have several; a handle belongs to one thing. */
  addHandle(id: string, handle: string) {
    const h = normalizeHandle(handle);
    const taken = this.db.query<{ id: string }, [string]>("SELECT id FROM handle WHERE handle = ?").get(h);
    if (taken && taken.id !== id) {
      const other = this.getNode(taken.id);
      throw new Error(`handle ${h} is already taken by ${other?.kind ?? "?"} ${taken.id} (${other?.name ?? "?"})`);
    }
    this.db.run("INSERT OR IGNORE INTO handle(handle, id) VALUES (?, ?)", [h, id]);
  }

  createComp(o: { title: string; handle?: string | null; parentId?: string | null; sortOrder?: string | null; description?: string | null }): string {
    const id = newId("comp");
    this.db.run("INSERT INTO comp(id, parent_id, sort_order, name, description) VALUES (?, ?, ?, ?, ?)", [id, o.parentId ?? null, o.sortOrder ?? null, o.title, o.description ?? null]);
    if (o.handle) this.addHandle(id, o.handle);
    return id;
  }

  createRec(o: { title: string; handle?: string | null; description?: string | null }): string {
    const id = newId("rec");
    this.db.run("INSERT INTO rec(id, name, description) VALUES (?, ?, ?)", [id, o.title, o.description ?? null]);
    if (o.handle) this.addHandle(id, o.handle);
    return id;
  }

  createPerson(o: { name: string; handle: string; sortName?: string | null; description?: string | null }): string {
    const id = newId("person");
    this.db.run("INSERT INTO person(id, name, sort_name, description) VALUES (?, ?, ?, ?)", [id, o.name, o.sortName ?? null, o.description ?? null]);
    this.addHandle(id, o.handle);
    return id;
  }

  createGroup(o: { name: string; handle: string; sortName?: string | null; description?: string | null }): string {
    const id = newId("group");
    this.db.run("INSERT INTO grp(id, name, sort_name, description) VALUES (?, ?, ?, ?)", [id, o.name, o.sortName ?? null, o.description ?? null]);
    this.addHandle(id, o.handle);
    return id;
  }

  /** `name` is what the UI shows ("string quartet"); defaults to the handle with spaces. */
  createTag(o: { handle: string; name?: string | null; category: string; description?: string | null }): string {
    const handle = normalizeHandle(o.handle);
    const existing = this.resolve(handle);
    if (existing) {
      if (existing.kind !== "tag") throw new Error(`handle ${handle} is already a ${existing.kind}`);
      return existing.id;
    }
    const id = newId("tag");
    this.db.run("INSERT INTO tag(id, name, category, description) VALUES (?, ?, ?, ?)", [id, o.name ?? handle.replace(/_/g, " "), o.category, o.description ?? null]);
    this.addHandle(id, handle);
    return id;
  }

  createMedia(o: {
    name?: string | null;
    kind?: "audio" | "video";
    location?: string | null;
    sampleRate?: number | null;
    durationSamples?: number | null;
    channels?: number | null;
    bitDepth?: number | null;
    codec?: string | null;
    container?: string | null;
    bitRate?: number | null;
    sizeBytes?: number | null;
    description?: string | null;
  }): string {
    const id = newId("media");
    this.db.run(
      `INSERT INTO media(id, name, kind, location, sample_rate, duration_samples, channels, bit_depth, codec, container, bit_rate, size_bytes, description)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      [
        id, o.name ?? o.location ?? "media", o.kind ?? "audio", o.location ?? null, o.sampleRate ?? null, o.durationSamples ?? null, o.channels ?? null, o.bitDepth ?? null,
        o.codec ?? null, o.container ?? null, o.bitRate ?? null, o.sizeBytes ?? null, o.description ?? null,
      ],
    );
    return id;
  }

  /**
   * Delete a thing and what hangs off it: handles, links, taggings, properties;
   * a rec's spans (last first); a comp's children (deepest first). Foreign keys
   * RESTRICT, so a comp still performed by some span, or a media still used,
   * refuses to go — the application decides what to do about that.
   */
  deleteNode(id: string) {
    const kind = kindOf(id);
    if (!kind || kind === "link") throw new Error(`not a thing id: ${id}`);
    this.transaction(() => {
      if (kind === "rec") {
        for (const { id: sid } of this.db.query<{ id: string }, [string]>("SELECT id FROM span WHERE rec_id = ? ORDER BY sort_order DESC").all(id)) this.deleteNode(sid);
      }
      if (kind === "comp") {
        for (const { id: cid } of this.db.query<{ id: string }, [string]>("SELECT id FROM comp WHERE parent_id = ?").all(id)) this.deleteNode(cid);
      }
      this.db.run(`DELETE FROM ${TABLE[kind]} WHERE id = ?`, [id]);
      this.db.run("DELETE FROM handle WHERE id = ?", [id]);
      this.db.run("DELETE FROM link WHERE on_id = ? OR to_id = ?", [id, id]);
      this.db.run("DELETE FROM tagging WHERE node_id = ?", [id]);
      this.db.run("DELETE FROM property WHERE node_id = ?", [id]);
    });
  }

  // ---- links --------------------------------------------------------------

  /** A directed link: `onId <type> toId`, e.g. rec conducted_by Solti. */
  addLink(o: { type: string; onId: string; toId: string; label?: string | null; sortOrder?: string | null }): string {
    const id = newId("link");
    this.db.run("INSERT OR IGNORE INTO link(id, type, on_id, to_id, label, sort_order) VALUES (?, ?, ?, ?, ?, ?)", [id, o.type, o.onId, o.toId, o.label ?? null, o.sortOrder ?? null]);
    return id;
  }

  // ---- tags ---------------------------------------------------------------

  requireTag(handle: string): NodeRow {
    return this.require(handle, "tag");
  }

  addImplication(tagHandle: string, impliedHandle: string) {
    this.db.run("INSERT OR IGNORE INTO tag_implication(tag_id, implied_tag_id) VALUES (?, ?)", [this.requireTag(tagHandle).id, this.requireTag(impliedHandle).id]);
  }

  tagNode(nodeId: string, tagHandle: string) {
    this.db.run("INSERT OR IGNORE INTO tagging(node_id, tag_id) VALUES (?, ?)", [nodeId, this.requireTag(tagHandle).id]);
  }

  // ---- properties ---------------------------------------------------------

  setProperty(nodeId: string, key: string, value: string | number) {
    const k = normalizeHandle(key);
    const v = String(value).trim();
    this.db.run("INSERT OR IGNORE INTO property(node_id, key, value) VALUES (?, ?, ?)", [nodeId, k, v]);
  }

  /** Apply seed tokens: bare = tag, key=value = property. */
  applyTokens(nodeId: string, tokens: readonly string[] | undefined) {
    for (const raw of tokens ?? []) {
      const t = parseToken(raw);
      if (t.kind === "tag") this.tagNode(nodeId, t.handle);
      else this.setProperty(nodeId, t.key, t.value);
    }
  }

  // ---- spans --------------------------------------------------------------

  /**
   * Replace all spans of a rec, in order, inside one transaction (the only way
   * span geometry changes). Deletes from the end backwards, inserts first to
   * last, so the triggers always see a consistent neighbour.
   */
  replaceRecSpans(recId: string, spans: readonly SpanInput[]): string[] {
    return this.transaction(() => {
      const old = this.db.query<{ id: string }, [string]>("SELECT id FROM span WHERE rec_id = ? ORDER BY sort_order DESC").all(recId);
      for (const { id } of old) this.deleteNode(id);
      const keys = sortKeys(spans.length);
      return spans.map((sp, i) => {
        const id = newId("span");
        if (!sp.compId && !sp.name) throw new Error(`span ${i + 1} of rec ${recId} has neither a comp nor a name`);
        this.db.run("INSERT INTO span(id, rec_id, sort_order, media_id, start_sample, end_sample, comp_id, name, description) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", [
          id, recId, keys[i], sp.mediaId, sp.startSample ?? 0, sp.endSample ?? null, sp.compId ?? null, sp.name ?? null, sp.description ?? null,
        ]);
        this.applyTokens(id, sp.tokens);
        return id;
      });
    });
  }

  getRecSpans(recId: string): (SpanInput & { id: string; sortOrder: string; startSample: number })[] {
    return this.db
      .query<{ id: string; sort_order: string; media_id: string; start_sample: number; end_sample: number | null; comp_id: string | null; name: string | null; description: string | null }, [string]>(
        "SELECT id, sort_order, media_id, start_sample, end_sample, comp_id, name, description FROM span WHERE rec_id = ? ORDER BY sort_order",
      )
      .all(recId)
      .map((r) => ({ id: r.id, sortOrder: r.sort_order, mediaId: r.media_id, startSample: r.start_sample, endSample: r.end_sample, compId: r.comp_id, name: r.name, description: r.description }));
  }

  /** Cut a span in two at `atSample`. The first half keeps its comp; the second gets `second.compId`. */
  splitSpan(spanId: string, atSample: number, second: { compId?: string | null; name?: string | null; tokens?: string[] }): [string, string] {
    return this.transaction(() => {
      const row = this.db.query<{ rec_id: string }, [string]>("SELECT rec_id FROM span WHERE id = ?").get(spanId);
      if (!row) throw new Error(`no span ${spanId}`);
      const tokensOf = (id: string) => [
        ...this.db.query<{ handle: string }, [string]>("SELECT h.handle FROM tagging g JOIN handle h ON h.id = g.tag_id WHERE g.node_id = ? GROUP BY g.tag_id").all(id).map((t) => t.handle),
        ...this.db.query<{ key: string; value: string }, [string]>("SELECT key, value FROM property WHERE node_id = ?").all(id).map((p) => `${p.key}=${p.value}`),
      ];
      const next: SpanInput[] = [];
      let idx = -1;
      for (const sp of this.getRecSpans(row.rec_id)) {
        const tokens = tokensOf(sp.id);
        if (sp.id !== spanId) {
          next.push({ ...sp, tokens });
          continue;
        }
        const end = sp.endSample ?? this.db.query<{ d: number | null }, [string]>("SELECT duration_samples AS d FROM media WHERE id = ?").get(sp.mediaId)?.d ?? null;
        if (atSample <= sp.startSample || (end !== null && atSample >= end)) throw new Error(`split point ${atSample} outside span [${sp.startSample}, ${end})`);
        idx = next.length;
        next.push({ ...sp, endSample: atSample, tokens });
        next.push({ mediaId: sp.mediaId, startSample: atSample, endSample: sp.endSample, compId: second.compId ?? null, name: second.name ?? null, tokens: [...tokens, ...(second.tokens ?? [])] });
      }
      const ids = this.replaceRecSpans(row.rec_id, next);
      return [ids[idx], ids[idx + 1]];
    });
  }
}
