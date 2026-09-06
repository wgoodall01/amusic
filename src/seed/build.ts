/**
 * Turns a SampleSpec into rows, pulling media/release metadata for each
 * referenced track out of the parsed iTunes library.
 *
 * A RecSpec's `tracks` slots are walked against the leaves of the target comp:
 *   number           → one media file, one span performing that leaf
 *   null             → leaf absent from this recording
 *   {id, covers: n}  → one media file, n spans: the file holds n leaves with
 *                      no known cut points, so boundaries are spaced evenly
 *                      and every span after the first is tagged boundary_estimated
 * `whole` → each listed file is one span performing the target comp itself.
 */
import type { AmusicDb, SpanInput } from "../db/db.ts";
import type { Library, Track } from "../itunes/library.ts";
import type { CompSpec, CreditSpec, RecSpec, SampleSpec } from "./types.ts";

interface CompNode {
  id: number;
  spec: CompSpec;
  children: CompNode[];
}

type Handle = { kind: "person" | "ensemble"; id: number };

const CODECS: Record<string, [codec: string, container: string]> = {
  "AAC audio file": ["aac", "m4a"],
  "Purchased AAC audio file": ["aac", "m4a"],
  "Apple Lossless audio file": ["alac", "m4a"],
  "MPEG audio file": ["mp3", "mp3"],
  "WAV audio file": ["pcm_s16le", "wav"],
};

export interface BuildReport {
  works: number;
  comps: number;
  recs: number;
  spans: number;
  media: number;
  releases: number;
}

export function buildSample(db: AmusicDb, lib: Library, spec: SampleSpec): BuildReport {
  const tracks = new Map<number, Track>(lib.tracks.map((t) => [t.trackId, t]));
  const who = new Map<string, Handle>();
  const report: BuildReport = { works: 0, comps: 0, recs: 0, spans: 0, media: 0, releases: 0 };

  const resolveWho = (h: string): Handle => {
    const r = who.get(h);
    if (!r) throw new Error(`unknown person/ensemble handle: ${h}`);
    return r;
  };

  const applyCredits = (nodeId: number, credits: CreditSpec[] | undefined) => {
    credits?.forEach((c, i) => {
      const h = resolveWho(c.who);
      db.addCredit({
        nodeId,
        personId: h.kind === "person" ? h.id : null,
        ensembleId: h.kind === "ensemble" ? h.id : null,
        role: c.role,
        detail: c.detail ?? null,
        position: i + 1,
      });
    });
  };

  const createCompTree = (c: CompSpec, parentId: number | null, position: number | null): CompNode => {
    const id = db.createComp({ title: c.title, parentId, position, notes: c.notes ?? null });
    report.comps++;
    db.tagNodes(id, c.tags);
    applyCredits(id, c.credits);
    c.aliases?.forEach((a) => db.addAlias(id, a));
    const children = (c.parts ?? []).map((p, i) => createCompTree(p, id, i + 1));
    return { id, spec: c, children };
  };

  const leavesOf = (n: CompNode): CompNode[] => (n.children.length ? n.children.flatMap(leavesOf) : [n]);

  const resolvePath = (root: CompNode, path: string[]): CompNode => {
    let cur = root;
    for (const seg of path) {
      const next = cur.children.find((ch) => ch.spec.title === seg);
      if (!next) {
        const avail = cur.children.map((ch) => ch.spec.title).join(" | ");
        throw new Error(`rec path segment ${JSON.stringify(seg)} not found under ${JSON.stringify(cur.spec.title)}; children: ${avail}`);
      }
      cur = next;
    }
    return cur;
  };

  /** Import one iTunes track as a media row (idempotent), returning { id, durationSamples }. */
  const importTrack = (trackId: number): { id: number; durationSamples: number | null } => {
    const t = tracks.get(trackId);
    if (!t) throw new Error(`iTunes track ${trackId} not in library`);
    const durationSamples =
      t.sampleRate && t.totalTimeMs !== undefined ? Math.round((t.totalTimeMs * t.sampleRate) / 1000) : null;
    const existing = db.findMediaBySource("itunes", t.persistentId);
    if (existing) return { id: existing, durationSamples };
    const [codec, container] = t.kind ? (CODECS[t.kind] ?? [t.kind, null]) : [null, null];
    const mediaId = db.createMedia({
      kind: t.hasVideo ? "video" : "audio",
      location: t.location ?? null,
      sampleRate: t.sampleRate ?? null,
      durationSamples,
      bitRate: t.bitRate ?? null,
      sizeBytes: t.size ?? null,
      codec,
      container,
      source: "itunes",
      sourceId: t.persistentId,
      sourceTitle: t.name ?? null,
      sourceJson: JSON.stringify(t),
    });
    report.media++;
    db.addExternalId(mediaId, "itunes", t.persistentId);
    if (t.album) {
      let releaseId = db.findRelease(t.album);
      if (releaseId === undefined) {
        releaseId = db.createRelease({ title: t.album });
        report.releases++;
        if (t.year) db.tagNode(releaseId, `released=${t.year}`, "import");
        if (t.compilation) db.tagNode(releaseId, "compilation", "import");
      }
      db.addReleaseItem({ releaseId, mediaId, disc: t.discNumber ?? null, track: t.trackNumber ?? null });
    }
    return { id: mediaId, durationSamples };
  };

  const createRec = (root: CompNode, r: RecSpec) => {
    const target = resolvePath(root, r.of ?? []);
    const recId = db.createRec({ title: r.title ?? null, notes: r.notes ?? null });
    report.recs++;
    db.tagNodes(recId, r.tags);
    applyCredits(recId, r.credits);

    const spans: SpanInput[] = [];
    if (r.whole) {
      for (const trackId of r.whole) spans.push({ mediaId: importTrack(trackId).id, compId: target.id });
    } else if (r.tracks) {
      const leaves = leavesOf(target);
      const covered = r.tracks.reduce<number>((n, s) => n + (s !== null && typeof s === "object" ? s.covers : 1), 0);
      if (covered !== leaves.length) {
        throw new Error(
          `rec of ${JSON.stringify(target.spec.title)}: ${r.tracks.length} slots cover ${covered} leaves but the comp has ${leaves.length}`,
        );
      }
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
          const start = Math.round((m.durationSamples * k) / slot.covers);
          const end = k === slot.covers - 1 ? null : Math.round((m.durationSamples * (k + 1)) / slot.covers);
          spans.push({
            mediaId: m.id,
            startSample: start,
            endSample: end,
            compId: leaves[li++].id,
            tags: k === 0 ? [] : ["boundary_estimated"],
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
      const id = db.createPerson({ name: p.name, sortName: p.sort ?? null, notes: p.notes ?? null });
      db.tagNodes(id, p.tags);
      p.aliases?.forEach((a) => db.addAlias(id, a));
      who.set(h, { kind: "person", id });
    }
    for (const [h, e] of Object.entries(spec.ensembles)) {
      const id = db.createEnsemble({ name: e.name, sortName: e.sort ?? null, notes: e.notes ?? null });
      db.tagNodes(id, e.tags);
      e.aliases?.forEach((a) => db.addAlias(id, a));
      who.set(h, { kind: "ensemble", id });
      for (const [mh, detail] of e.members ?? []) {
        const m = resolveWho(mh);
        if (m.kind !== "person") throw new Error(`ensemble member ${mh} is not a person`);
        db.addEnsembleMember({ ensembleId: id, personId: m.id, detail: detail ?? null });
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
