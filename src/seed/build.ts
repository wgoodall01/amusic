/**
 * Turns a SampleSpec into rows, pulling media/release metadata for each
 * referenced track out of the parsed iTunes library.
 *
 * Credits become links (role → link type, detail → label). Seed tokens become
 * tags or properties. Person/group keys become handles; comps and recs only get
 * a handle when the seed gives one.
 */
import type { AmusicDb, SpanInput } from "../db/db.ts";
import { sortKeys } from "../db/db.ts";
import type { Library, Track } from "../itunes/library.ts";
import type { CompSpec, CreditSpec, RecSpec, SampleSpec } from "./types.ts";

interface CompNode {
  id: string;
  spec: CompSpec;
  children: CompNode[];
}

const CODECS: Record<string, [codec: string, container: string]> = {
  "AAC audio file": ["aac", "m4a"],
  "Purchased AAC audio file": ["aac", "m4a"],
  "Apple Lossless audio file": ["alac", "m4a"],
  "MPEG audio file": ["mp3", "mp3"],
  "WAV audio file": ["pcm_s16le", "wav"],
};

/** Seed credit roles → link types. The role name becomes the label when it carries meaning. */
const ROLE_LINKS: Record<string, [type: string, labelFromRole?: boolean]> = {
  composer: ["composed_by"],
  lyricist: ["words_by", true],
  librettist: ["words_by", true],
  poet: ["words_by", true],
  arranger: ["arranged_by"],
  completer: ["completed_by"],
  performer: ["performed_by"],
  group: ["performed_by"],
  soloist: ["soloist"],
  singer: ["sung_by"],
  conductor: ["conducted_by"],
  leader: ["led_by"],
  narrator: ["narrated_by"],
};

export interface BuildReport {
  works: number;
  comps: number;
  recs: number;
  spans: number;
  media: number;
  links: number;
}

export function buildSample(db: AmusicDb, lib: Library, spec: SampleSpec): BuildReport {
  const tracks = new Map<number, Track>(lib.tracks.map((t) => [t.trackId, t]));
  const report: BuildReport = { works: 0, comps: 0, recs: 0, spans: 0, media: 0, links: 0 };

  const who = (h: string) => {
    const n = db.resolve(h);
    if (!n || (n.kind !== "person" && n.kind !== "group")) throw new Error(`unknown person/group handle: ${h}`);
    return n.id;
  };

  const applyCredits = (nodeId: string, credits: CreditSpec[] | undefined) => {
    const keys = sortKeys(credits?.length ?? 0);
    credits?.forEach((c, i) => {
      const m = ROLE_LINKS[c.role];
      if (!m) throw new Error(`unknown credit role: ${c.role}`);
      const [type, labelFromRole] = m;
      const label = [labelFromRole ? c.role : null, c.detail ?? null].filter(Boolean).join(": ") || null;
      db.addLink({ type, onId: nodeId, toId: who(c.who), label, sortOrder: keys[i] });
      report.links++;
    });
  };

  const createCompTree = (c: CompSpec, parentId: string | null, sortOrder: string | null): CompNode => {
    const id = db.createComp({ title: c.title, handle: c.handle ?? null, parentId, sortOrder, description: c.description ?? null });
    report.comps++;
    db.applyTokens(id, c.tags);
    applyCredits(id, c.credits);
    c.aliases?.forEach((a) => tryHandle(db, id, a));
    const keys = sortKeys(c.parts?.length ?? 0);
    const children = (c.parts ?? []).map((p, i) => createCompTree(p, id, keys[i]));
    return { id, spec: c, children };
  };

  const leavesOf = (n: CompNode): CompNode[] => (n.children.length ? n.children.flatMap(leavesOf) : [n]);

  const resolvePath = (root: CompNode, path: string[]): CompNode => {
    let cur = root;
    for (const seg of path) {
      const next = cur.children.find((ch) => ch.spec.title === seg);
      if (!next) throw new Error(`rec path segment ${JSON.stringify(seg)} not found under ${JSON.stringify(cur.spec.title)}; children: ${cur.children.map((ch) => ch.spec.title).join(" | ")}`);
      cur = next;
    }
    return cur;
  };

  const mediaByTrack = new Map<number, string>();
  const importTrack = (trackId: number): { id: string; durationSamples: number | null } => {
    const t = tracks.get(trackId);
    if (!t) throw new Error(`iTunes track ${trackId} not in library`);
    const durationSamples = t.sampleRate && t.totalTimeMs !== undefined ? Math.round((t.totalTimeMs * t.sampleRate) / 1000) : null;
    const existing = mediaByTrack.get(trackId);
    if (existing) return { id: existing, durationSamples };
    const [codec, container] = t.kind ? (CODECS[t.kind] ?? [t.kind, null]) : [null, null];
    const mediaId = db.createMedia({
      name: t.name ?? t.location ?? `track ${trackId}`,
      kind: t.hasVideo ? "video" : "audio",
      location: t.location ?? null,
      sampleRate: t.sampleRate ?? null,
      durationSamples,
      bitRate: t.bitRate ?? null,
      sizeBytes: t.size ?? null,
      codec,
      container,
    });
    mediaByTrack.set(trackId, mediaId);
    report.media++;
    db.setProperty(mediaId, "itunes_id", t.persistentId);
    // Albums are provenance only; keep them as properties on the file.
    if (t.album) db.setProperty(mediaId, "album", t.album);
    if (t.discNumber) db.setProperty(mediaId, "disc", t.discNumber);
    if (t.trackNumber) db.setProperty(mediaId, "track", t.trackNumber);
    if (t.year) db.setProperty(mediaId, "released", t.year);
    return { id: mediaId, durationSamples };
  };

  const createRec = (root: CompNode, r: RecSpec) => {
    const target = resolvePath(root, r.of ?? []);
    const title = r.title ?? `${target.spec.title} (${r.credits?.[0]?.who ?? "unknown"})`;
    const recId = db.createRec({ title, handle: r.handle ?? null, description: r.description ?? null });
    report.recs++;
    db.applyTokens(recId, r.tags);
    applyCredits(recId, r.credits);

    const spans: SpanInput[] = [];
    if (r.whole) {
      for (const trackId of r.whole) spans.push({ mediaId: importTrack(trackId).id, compId: target.id });
    } else if (r.tracks) {
      const leaves = leavesOf(target);
      const covered = r.tracks.reduce<number>((n, s) => n + (s !== null && typeof s === "object" ? s.covers : 1), 0);
      if (covered !== leaves.length) throw new Error(`rec of ${JSON.stringify(target.spec.title)}: slots cover ${covered} leaves but the comp has ${leaves.length}`);
      let li = 0;
      for (const slot of r.tracks) {
        if (slot === null) {
          li++;
          continue;
        }
        if (typeof slot === "number") {
          spans.push({ mediaId: importTrack(slot).id, compId: leaves[li++].id });
          continue;
        }
        const m = importTrack(slot.id);
        if (m.durationSamples === null) throw new Error(`track ${slot.id} has no duration; cannot estimate ${slot.covers} boundaries`);
        for (let k = 0; k < slot.covers; k++) {
          spans.push({
            mediaId: m.id,
            startSample: Math.round((m.durationSamples * k) / slot.covers),
            endSample: k === slot.covers - 1 ? null : Math.round((m.durationSamples * (k + 1)) / slot.covers),
            compId: leaves[li++].id,
            tokens: k === 0 ? [] : ["boundary_estimated"],
          });
        }
      }
    } else {
      throw new Error(`rec of ${JSON.stringify(target.spec.title)} has neither tracks nor whole`);
    }
    report.spans += db.replaceRecSpans(recId, spans).length;
  };

  db.transaction(() => {
    for (const [h, p] of Object.entries(spec.people)) {
      const id = db.createPerson({ name: p.name, handle: h, sortName: p.sort ?? null, description: p.description ?? null });
      db.applyTokens(id, p.tags);
      p.aliases?.forEach((a) => tryHandle(db, id, a));
    }
    for (const [h, g] of Object.entries(spec.groups)) {
      const id = db.createGroup({ name: g.name, handle: h, sortName: g.sort ?? null, description: g.description ?? null });
      db.applyTokens(id, g.tags);
      g.aliases?.forEach((a) => tryHandle(db, id, a));
      for (const [mh, label] of g.members ?? []) {
        db.addLink({ type: "member_of", onId: db.require(mh, "person").id, toId: id, label: label ?? null });
        report.links++;
      }
    }
    for (const w of spec.works) {
      const root = createCompTree(w, null, null);
      report.works++;
      db.tagNode(root.id, "demo_sample");
      for (const r of w.recs) createRec(root, r);
    }
  });
  return report;
}

/** Aliases become extra handles; one that is already taken is skipped rather than fatal. */
function tryHandle(db: AmusicDb, id: string, alias: string) {
  try {
    db.addHandle(id, alias);
  } catch {
    /* taken by another thing; the primary handle still works */
  }
}
