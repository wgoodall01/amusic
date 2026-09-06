/**
 * Trigger-level tests for span invariants. Run with `bun test`.
 */
import { describe, expect, test } from "bun:test";
import { AmusicDb } from "./db.ts";
import { seedVocabulary } from "../seed/vocabulary.ts";

function fixture() {
  const db = new AmusicDb(":memory:");
  seedVocabulary(db);
  const work = db.createComp({ title: "Work" });
  const m1 = db.createComp({ title: "I", parentId: work, position: 1 });
  const m2 = db.createComp({ title: "II", parentId: work, position: 2 });
  const m3 = db.createComp({ title: "III", parentId: work, position: 3 });
  const media = (durationSamples: number) => db.createMedia({ sampleRate: 44100, durationSamples, sourceId: `t${Math.random()}` });
  return { db, work, m1, m2, m3, media };
}

describe("span invariants", () => {
  test("one file, three contiguous spans, last to media end", () => {
    const { db, m1, m2, m3, media } = fixture();
    const f = media(3_000_000);
    const rec = db.createRec({ title: "r" });
    const ids = db.replaceRecSpans(rec, [
      { mediaId: f, startSample: 0, endSample: 1_000_000, compId: m1 },
      { mediaId: f, startSample: 1_000_000, endSample: 2_000_000, compId: m2 },
      { mediaId: f, startSample: 2_000_000, endSample: null, compId: m3 },
    ]);
    expect(ids).toHaveLength(3);
    const iv = db.db.query("SELECT length_s, end_sample FROM span_interval WHERE rec_id = ? ORDER BY position").all(rec) as any[];
    expect(iv.map((r) => r.end_sample)).toEqual([1_000_000, 2_000_000, 3_000_000]);
    expect(iv[0].length_s).toBeCloseTo(22.6757, 3);
  });

  test("gap between spans on the same media is refused", () => {
    const { db, m1, m2, media } = fixture();
    const f = media(3_000_000);
    const rec = db.createRec({});
    expect(() =>
      db.replaceRecSpans(rec, [
        { mediaId: f, startSample: 0, endSample: 1_000_000, compId: m1 },
        { mediaId: f, startSample: 1_000_001, endSample: null, compId: m2 },
      ]),
    ).toThrow(/not contiguous/);
    // the failed transaction left nothing behind
    expect((db.db.query("SELECT COUNT(*) AS n FROM span").get() as any).n).toBe(0);
    expect((db.db.query("SELECT COUNT(*) AS n FROM node WHERE kind = 'span'").get() as any).n).toBe(0);
  });

  test("a NULL-ended span cannot be followed by another span on the same media", () => {
    const { db, m1, m2, media } = fixture();
    const f = media(3_000_000);
    const rec = db.createRec({});
    expect(() =>
      db.replaceRecSpans(rec, [
        { mediaId: f, startSample: 0, endSample: null, compId: m1 },
        { mediaId: f, startSample: 1_000_000, endSample: null, compId: m2 },
      ]),
    ).toThrow(/not contiguous/);
  });

  test("interleaving media A, B, A is refused", () => {
    const { db, m1, m2, m3, media } = fixture();
    const a = media(2_000_000);
    const b = media(2_000_000);
    const rec = db.createRec({});
    expect(() =>
      db.replaceRecSpans(rec, [
        { mediaId: a, startSample: 0, endSample: 1_000_000, compId: m1 },
        { mediaId: b, compId: m2 },
        { mediaId: a, startSample: 1_000_000, compId: m3 },
      ]),
    ).toThrow(/consecutive/);
  });

  test("a movement split across two files: two spans, different media, no constraint at the seam", () => {
    const { db, m1, m2, media } = fixture();
    const a = media(2_000_000);
    const b = media(2_000_000);
    const rec = db.createRec({});
    const ids = db.replaceRecSpans(rec, [
      { mediaId: a, compId: m1 },
      { mediaId: b, startSample: 0, endSample: 500_000, compId: m1 },
      { mediaId: b, startSample: 500_000, compId: m2 },
    ]);
    expect(ids).toHaveLength(3);
    const d = db.db.query("SELECT spans, files, length_s FROM rec_duration WHERE rec_id = ?").get(rec) as any;
    expect(d.spans).toBe(3);
    expect(d.files).toBe(2);
    expect(d.length_s).toBeCloseTo(4_000_000 / 44100, 3);
  });

  test("two recs share one file back to back; overlap is refused", () => {
    const { db, work, media } = fixture();
    const f = media(4_000_000);
    const r1 = db.createRec({ title: "first performance" });
    const r2 = db.createRec({ title: "second performance" });
    db.replaceRecSpans(r1, [{ mediaId: f, startSample: 0, endSample: 2_000_000, compId: work }]);
    db.replaceRecSpans(r2, [{ mediaId: f, startSample: 2_000_000, endSample: null, compId: work }]);
    expect((db.db.query("SELECT COUNT(*) AS n FROM rec_comp WHERE comp_id = ?").get(work) as any).n).toBe(2);
    // r2 tries to reach back into r1's territory
    expect(() => db.replaceRecSpans(r2, [{ mediaId: f, startSample: 1_999_999, endSample: null, compId: work }])).toThrow(/overlaps/);
    // r1 tries to run to the end while r2 holds the tail
    expect(() => db.replaceRecSpans(r1, [{ mediaId: f, startSample: 0, endSample: null, compId: work }])).toThrow(/overlaps/);
  });

  test("end_sample beyond media duration is refused", () => {
    const { db, m1, media } = fixture();
    const f = media(1000);
    const rec = db.createRec({});
    expect(() => db.replaceRecSpans(rec, [{ mediaId: f, startSample: 0, endSample: 1001, compId: m1 }])).toThrow(/beyond media duration/);
  });

  test("geometry cannot be edited in place; comp/title can", () => {
    const { db, m1, m2, media } = fixture();
    const f = media(1000);
    const rec = db.createRec({});
    const [id] = db.replaceRecSpans(rec, [{ mediaId: f, compId: m1 }]);
    expect(() => db.db.run("UPDATE span SET start_sample = 5 WHERE id = ?", [id])).toThrow(/immutable/);
    expect(() => db.db.run("UPDATE span SET position = 7 WHERE id = ?", [id])).toThrow(/immutable/);
    db.db.run("UPDATE span SET comp_id = ?, title = 'x' WHERE id = ?", [m2, id]);
    expect((db.db.query("SELECT comp_id FROM span WHERE id = ?").get(id) as any).comp_id).toBe(m2);
  });

  test("deleting a middle span is refused; deleting the rec cascades cleanly", () => {
    const { db, m1, m2, m3, media } = fixture();
    const f = media(3000);
    const rec = db.createRec({});
    const [a, b, c] = db.replaceRecSpans(rec, [
      { mediaId: f, startSample: 0, endSample: 1000, compId: m1 },
      { mediaId: f, startSample: 1000, endSample: 2000, compId: m2 },
      { mediaId: f, startSample: 2000, compId: m3 },
    ]);
    expect(() => db.db.run("DELETE FROM span WHERE id = ?", [b])).toThrow(/gap/);
    db.db.run("DELETE FROM span WHERE id = ?", [c]); // from the end: fine
    db.db.run("DELETE FROM rec WHERE id = ?", [rec]);
    expect((db.db.query("SELECT COUNT(*) AS n FROM span").get() as any).n).toBe(0);
    expect((db.db.query("SELECT COUNT(*) AS n FROM node WHERE kind IN ('span','rec')").get() as any).n).toBe(0);
    void a;
  });

  test("splitSpan cuts one span in two, keeps tags, renumbers", () => {
    const { db, work, m1, m2, media } = fixture();
    const f = media(2_000_000);
    const rec = db.createRec({});
    db.tagNode(rec, "live");
    const [only] = db.replaceRecSpans(rec, [{ mediaId: f, compId: work, tags: ["attacca"] }]);
    const [first, second] = db.splitSpan(only, 800_000, { compId: m2, tags: ["boundary_estimated"] });
    db.db.run("UPDATE span SET comp_id = ? WHERE id = ?", [m1, first]);
    const rows = db.db.query("SELECT position, start_sample, end_sample, comp_id FROM span WHERE rec_id = ? ORDER BY position").all(rec) as any[];
    expect(rows).toEqual([
      { position: 1, start_sample: 0, end_sample: 800_000, comp_id: m1 },
      { position: 2, start_sample: 800_000, end_sample: null, comp_id: m2 },
    ]);
    const tags = (id: number) => (db.db.query("SELECT t.name FROM span_tag st JOIN tag t ON t.id = st.tag_id WHERE st.span_id = ? ORDER BY t.name").all(id) as any[]).map((r) => r.name);
    expect(tags(first)).toContain("attacca");
    expect(tags(first)).toContain("live"); // inherited from the rec
    expect(tags(second)).toContain("boundary_estimated");
    expect(tags(second)).toContain("attacca");
    expect(() => db.splitSpan(second, 100, { compId: null })).toThrow(/outside span/);
  });

  test("span_for_comp: exact, within, superset", () => {
    const { db, work, m1, m2, m3, media } = fixture();
    const f = media(3000);
    const split = db.createRec({ title: "split" });
    db.replaceRecSpans(split, [
      { mediaId: f, startSample: 0, endSample: 1000, compId: m1 },
      { mediaId: f, startSample: 1000, endSample: 2000, compId: m2 },
      { mediaId: f, startSample: 2000, compId: m3 },
    ]);
    const g = media(3000);
    const unsplit = db.createRec({ title: "unsplit" });
    db.replaceRecSpans(unsplit, [{ mediaId: g, compId: work }]);
    const rel = (comp: number) =>
      (db.db.query("SELECT rec_id, relation FROM span_for_comp WHERE comp_id = ? ORDER BY rec_id, position").all(comp) as any[]).map((r) => `${r.rec_id === split ? "split" : "unsplit"}:${r.relation}`);
    expect(rel(m2)).toEqual(["split:exact", "unsplit:superset"]);
    expect(rel(work)).toEqual(["split:within", "split:within", "split:within", "unsplit:exact"]);
  });
});
