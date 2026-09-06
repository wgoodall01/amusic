/**
 * Thin, typed layer over bun:sqlite for the amusic schema.
 *
 * Everything here is deliberately boring: create nodes, tag them, credit them.
 * Tag semantics (aliases, implications) live in SQL; this module only makes
 * sure names are normalized and values are typed before they hit the tables.
 */
import { Database } from "bun:sqlite";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export type NodeKind = "comp" | "rec" | "span" | "person" | "ensemble" | "release" | "media";
export type TagValue = string | number | null;
export type ValueType = "none" | "text" | "integer" | "real";

const SCHEMA_PATH = join(dirname(fileURLToPath(import.meta.url)), "schema.sql");

/** Tag names are lower_snake_case; this is the one place that enforces it. */
export function normalizeTagName(raw: string): string {
  const s = raw
    .trim()
    .toLowerCase()
    .replace(/[\s\-]+/g, "_")
    .replace(/[^a-z0-9_.]/g, "");
  if (!/^[a-z0-9]/.test(s)) throw new Error(`invalid tag name: ${JSON.stringify(raw)}`);
  return s;
}

/**
 * Parse a tag token as written in seed files / search boxes:
 *   "symphony"          -> { name: "symphony", value: null }
 *   "key=E minor"       -> { name: "key", value: "E minor" }
 *   "opus=16"           -> { name: "opus", value: 16 }
 */
export function parseTagToken(token: string): { name: string; value: TagValue } {
  const eq = token.indexOf("=");
  if (eq < 0) return { name: normalizeTagName(token), value: null };
  const name = normalizeTagName(token.slice(0, eq));
  const raw = token.slice(eq + 1).trim();
  return { name, value: coerceValue(raw) };
}

export function coerceValue(raw: string | number | null): TagValue {
  if (raw === null || raw === undefined) return null;
  if (typeof raw === "number") return raw;
  if (/^-?\d+$/.test(raw)) return Number.parseInt(raw, 10);
  if (/^-?\d+\.\d+$/.test(raw)) return Number.parseFloat(raw);
  return raw;
}

export interface SpanInput {
  mediaId: number;
  startSample?: number;          // default 0
  endSample?: number | null;     // null = to the end of the media
  compId?: number | null;        // null = not a composition (applause, remarks…)
  title?: string | null;
  notes?: string | null;
  tags?: string[];
}

export interface TagRow {
  id: number;
  name: string;
  category: string;
  value_type: ValueType;
  description: string | null;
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

  // ---- nodes ------------------------------------------------------------

  private newNode(kind: NodeKind): number {
    const row = this.db.query<{ id: number }, [string]>("INSERT INTO node(kind) VALUES (?) RETURNING id").get(kind);
    return row!.id;
  }

  createComp(o: { title: string; parentId?: number | null; position?: number | null; notes?: string | null }): number {
    const id = this.newNode("comp");
    this.db.run("INSERT INTO comp(id, parent_id, position, title, notes) VALUES (?, ?, ?, ?, ?)", [
      id,
      o.parentId ?? null,
      o.position ?? null,
      o.title,
      o.notes ?? null,
    ]);
    return id;
  }

  createRec(o: { title?: string | null; notes?: string | null }): number {
    const id = this.newNode("rec");
    this.db.run("INSERT INTO rec(id, title, notes) VALUES (?, ?, ?)", [id, o.title ?? null, o.notes ?? null]);
    return id;
  }

  createPerson(o: { name: string; sortName?: string | null; notes?: string | null }): number {
    const id = this.newNode("person");
    this.db.run("INSERT INTO person(id, name, sort_name, notes) VALUES (?, ?, ?, ?)", [
      id,
      o.name,
      o.sortName ?? null,
      o.notes ?? null,
    ]);
    return id;
  }

  createEnsemble(o: { name: string; sortName?: string | null; notes?: string | null }): number {
    const id = this.newNode("ensemble");
    this.db.run("INSERT INTO ensemble(id, name, sort_name, notes) VALUES (?, ?, ?, ?)", [
      id,
      o.name,
      o.sortName ?? null,
      o.notes ?? null,
    ]);
    return id;
  }

  addEnsembleMember(o: { ensembleId: number; personId: number; detail?: string | null; fromYear?: number | null; toYear?: number | null }) {
    this.db.run(
      "INSERT INTO ensemble_member(ensemble_id, person_id, detail, from_year, to_year) VALUES (?, ?, ?, ?, ?)",
      [o.ensembleId, o.personId, o.detail ?? null, o.fromYear ?? null, o.toYear ?? null],
    );
  }

  createRelease(o: { title: string; notes?: string | null }): number {
    const id = this.newNode("release");
    this.db.run("INSERT INTO release(id, title, notes) VALUES (?, ?, ?)", [id, o.title, o.notes ?? null]);
    return id;
  }

  findRelease(title: string): number | undefined {
    return this.db.query<{ id: number }, [string]>("SELECT id FROM release WHERE title = ?").get(title)?.id;
  }

  createMedia(o: {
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
    source?: string;
    sourceId?: string | null;
    sourceTitle?: string | null;
    sourceJson?: string | null;
  }): number {
    const id = this.newNode("media");
    this.db.run(
      `INSERT INTO media(id, kind, location, sample_rate, duration_samples, channels, bit_depth, codec, container, bit_rate, size_bytes, source, source_id, source_title, source_json)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      [
        id,
        o.kind ?? "audio",
        o.location ?? null,
        o.sampleRate ?? null,
        o.durationSamples ?? null,
        o.channels ?? null,
        o.bitDepth ?? null,
        o.codec ?? null,
        o.container ?? null,
        o.bitRate ?? null,
        o.sizeBytes ?? null,
        o.source ?? "itunes",
        o.sourceId ?? null,
        o.sourceTitle ?? null,
        o.sourceJson ?? null,
      ],
    );
    return id;
  }

  findMediaBySource(source: string, sourceId: string): number | undefined {
    return this.db
      .query<{ id: number }, [string, string]>("SELECT id FROM media WHERE source = ? AND source_id = ?")
      .get(source, sourceId)?.id;
  }

  /**
   * Replace all spans of a rec, in order, inside one transaction. This is the
   * only way span geometry changes (the future API is a single POST of the
   * whole rec). Existing spans are deleted from the last position backwards so
   * the gap trigger never fires; new spans are inserted first to last so the
   * contiguity triggers see their predecessors. Returns the new span ids.
   */
  replaceRecSpans(recId: number, spans: readonly SpanInput[]): number[] {
    return this.transaction(() => {
      const old = this.db
        .query<{ id: number }, [number]>("SELECT id FROM span WHERE rec_id = ? ORDER BY position DESC")
        .all(recId);
      for (const { id } of old) this.db.run("DELETE FROM span WHERE id = ?", [id]);
      return spans.map((sp, i) => {
        const id = this.newNode("span");
        this.db.run(
          "INSERT INTO span(id, rec_id, position, media_id, start_sample, end_sample, comp_id, title, notes) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
          [id, recId, i + 1, sp.mediaId, sp.startSample ?? 0, sp.endSample ?? null, sp.compId ?? null, sp.title ?? null, sp.notes ?? null],
        );
        this.tagNodes(id, sp.tags, "seed");
        return id;
      });
    });
  }

  getRecSpans(recId: number): (SpanInput & { id: number; position: number; startSample: number })[] {
    return this.db
      .query<{ id: number; position: number; media_id: number; start_sample: number; end_sample: number | null; comp_id: number | null; title: string | null; notes: string | null }, [number]>(
        "SELECT id, position, media_id, start_sample, end_sample, comp_id, title, notes FROM span WHERE rec_id = ? ORDER BY position",
      )
      .all(recId)
      .map((r) => ({ id: r.id, position: r.position, mediaId: r.media_id, startSample: r.start_sample, endSample: r.end_sample, compId: r.comp_id, title: r.title, notes: r.notes }));
  }

  /**
   * Cut a span in two at `atSample` (absolute, in the media's samples). The
   * first half keeps the span's comp; the second gets `compId`. Tags on the
   * original are re-applied to both halves. Implemented as a wholesale
   * replace, per the geometry-immutable rule.
   */
  splitSpan(spanId: number, atSample: number, second: { compId?: number | null; title?: string | null; tags?: string[] }): [number, number] {
    return this.transaction(() => {
      const row = this.db.query<{ rec_id: number }, [number]>("SELECT rec_id FROM span WHERE id = ?").get(spanId);
      if (!row) throw new Error(`no span ${spanId}`);
      const spans = this.getRecSpans(row.rec_id);
      const tagsOf = (id: number) =>
        this.db
          .query<{ name: string; value: string | number | null }, [number]>("SELECT t.name, g.value FROM tagging g JOIN tag t ON t.id = g.tag_id WHERE g.node_id = ?")
          .all(id)
          .map((t) => (t.value === null ? t.name : `${t.name}=${t.value}`));
      const next: SpanInput[] = [];
      let idx = -1;
      for (const sp of spans) {
        const tags = tagsOf(sp.id);
        if (sp.id !== spanId) {
          next.push({ ...sp, tags });
          continue;
        }
        const end = sp.endSample ?? this.db.query<{ d: number | null }, [number]>("SELECT duration_samples AS d FROM media WHERE id = ?").get(sp.mediaId)?.d ?? null;
        if (atSample <= sp.startSample || (end !== null && atSample >= end)) throw new Error(`split point ${atSample} outside span [${sp.startSample}, ${end})`);
        idx = next.length;
        next.push({ ...sp, endSample: atSample, tags });
        next.push({ mediaId: sp.mediaId, startSample: atSample, endSample: sp.endSample, compId: second.compId ?? null, title: second.title ?? null, tags: [...tags, ...(second.tags ?? [])] });
      }
      const ids = this.replaceRecSpans(row.rec_id, next);
      return [ids[idx], ids[idx + 1]];
    });
  }

  addReleaseItem(o: { releaseId: number; mediaId: number; disc?: number | null; track?: number | null }) {
    this.db.run("INSERT OR IGNORE INTO release_item(release_id, media_id, disc, track) VALUES (?, ?, ?, ?)", [
      o.releaseId,
      o.mediaId,
      o.disc ?? null,
      o.track ?? null,
    ]);
  }

  addAlias(nodeId: number, name: string, kind?: string | null) {
    this.db.run("INSERT OR IGNORE INTO alias(node_id, name, kind) VALUES (?, ?, ?)", [nodeId, name, kind ?? null]);
  }

  addExternalId(nodeId: number, source: string, value: string) {
    this.db.run("INSERT OR IGNORE INTO external_id(node_id, source, value) VALUES (?, ?, ?)", [nodeId, source, value]);
  }

  // ---- credits ----------------------------------------------------------

  ensureRole(name: string, appliesTo: "comp" | "rec" | "release" | "any", description?: string) {
    this.db.run("INSERT OR IGNORE INTO role(name, applies_to, description) VALUES (?, ?, ?)", [
      name,
      appliesTo,
      description ?? null,
    ]);
  }

  addCredit(o: {
    nodeId: number;
    personId?: number | null;
    ensembleId?: number | null;
    role: string;
    detail?: string | null;
    position?: number | null;
  }) {
    this.db.run("INSERT INTO credit(node_id, person_id, ensemble_id, role, detail, position) VALUES (?, ?, ?, ?, ?, ?)", [
      o.nodeId,
      o.personId ?? null,
      o.ensembleId ?? null,
      o.role,
      o.detail ?? null,
      o.position ?? null,
    ]);
  }

  // ---- tags -------------------------------------------------------------

  ensureTagCategory(name: string, description?: string, sortOrder = 0) {
    this.db.run("INSERT OR IGNORE INTO tag_category(name, description, sort_order) VALUES (?, ?, ?)", [
      name,
      description ?? null,
      sortOrder,
    ]);
  }

  ensureTag(name: string, category: string, valueType: ValueType = "none", description?: string): number {
    const n = normalizeTagName(name);
    const existing = this.getTag(n);
    if (existing) return existing.id;
    const row = this.db
      .query<{ id: number }, [string, string, string, string | null]>(
        "INSERT INTO tag(name, category, value_type, description) VALUES (?, ?, ?, ?) RETURNING id",
      )
      .get(n, category, valueType, description ?? null);
    return row!.id;
  }

  /** Resolve a tag name through aliases. Returns undefined if unknown. */
  getTag(name: string): TagRow | undefined {
    const n = normalizeTagName(name);
    return this.db
      .query<TagRow, [string, string]>(
        `SELECT t.* FROM tag t WHERE t.name = ?
         UNION ALL
         SELECT t.* FROM tag_alias a JOIN tag t ON t.id = a.tag_id WHERE a.alias = ?
         LIMIT 1`,
      )
      .get(n, n) ?? undefined;
  }

  requireTag(name: string): TagRow {
    const t = this.getTag(name);
    if (!t) throw new Error(`unknown tag: ${name} (add it to the vocabulary first)`);
    return t;
  }

  addTagAlias(alias: string, canonical: string) {
    const t = this.requireTag(canonical);
    this.db.run("INSERT OR IGNORE INTO tag_alias(alias, tag_id) VALUES (?, ?)", [normalizeTagName(alias), t.id]);
  }

  /** `implies("string_quartet", "chamber_music")` or `implies("key=E minor", "mode=minor")`. */
  addImplication(antecedent: string, consequent: string) {
    const a = parseTagToken(antecedent);
    const c = parseTagToken(consequent);
    const at = this.requireTag(a.name);
    const ct = this.requireTag(c.name);
    this.db.run(
      "INSERT INTO tag_implication(tag_id, value, implied_tag_id, implied_value) VALUES (?, ?, ?, ?)",
      [at.id, a.value, ct.id, c.value],
    );
  }

  /** Tag a node. `token` is "name" or "name=value". Unknown tags throw: vocabulary is curated. */
  tagNode(nodeId: number, token: string, source = "seed") {
    const { name, value } = parseTagToken(token);
    const t = this.requireTag(name);
    if (t.value_type === "none" && value !== null) throw new Error(`tag ${t.name} does not take a value (got ${token})`);
    if (t.value_type !== "none" && value === null) throw new Error(`tag ${t.name} requires a value`);
    if (t.value_type === "integer" && typeof value !== "number") throw new Error(`tag ${t.name} wants an integer (got ${token})`);
    this.db.run("INSERT OR IGNORE INTO tagging(node_id, tag_id, value, source) VALUES (?, ?, ?, ?)", [
      nodeId,
      t.id,
      value,
      source,
    ]);
  }

  tagNodes(nodeId: number, tokens: readonly string[] | undefined, source = "seed") {
    for (const tk of tokens ?? []) this.tagNode(nodeId, tk, source);
  }
}
