/**
 * Trigger-level tests: span invariants, link kind checks, handles, search. Run with `bun test`.
 */
import { describe, expect, test } from "bun:test";
import { AmusicDb } from "./db.ts";
import { search } from "./search.ts";
import { withPrelude } from "./queries.ts";
import { seedVocabulary } from "../seed/vocabulary.ts";

function fixture() {
  const db = new AmusicDb(":memory:");
  seedVocabulary(db);
  const work = db.createComp({ title: "Work", handle: "test_work" });
  const m1 = db.createComp({ title: "I", parentId: work, sortOrder: "a0" });
  const m2 = db.createComp({ title: "II", parentId: work, sortOrder: "a1" });
  const m3 = db.createComp({ title: "III", parentId: work, sortOrder: "a2" });
  const media = (durationSamples: number) => db.createMedia({ sampleRate: 44100, durationSamples });
  const q = (sql: string, ...p: any[]) => db.db.query(withPrelude(sql)).all(...p) as any[];
  const one = (sql: string, ...p: any[]) => db.db.query(withPrelude(sql)).get(...p) as any;
  return { db, work, m1, m2, m3, media, q, one };
}

describe("ids and handles", () => {
  test("ids are prefixed; handles are unique across kinds", () => {
    const { db, work } = fixture();
    expect(work).toMatch(/^cmp_[a-z0-9]{12}$/);
    const p = db.createPerson({ name: "Gustav Mahler", handle: "mahler" });
    expect(p).toMatch(/^psn_/);
    expect(db.resolve("mahler")!.id).toBe(p);
    expect(db.resolve("Mahler")!.id).toBe(p); // handles normalise
    expect(() => db.createPerson({ name: "X", handle: "symphony" })).toThrow(/already taken/); // a tag owns it
    expect(() => db.createTag({ handle: "mahler", category: "form" })).toThrow(/already a person/);
    db.addHandle(p, "Gustav Mahler"); // a second handle = an alias
    expect(db.resolve("gustav_mahler")!.id).toBe(p);
    expect(db.resolve(p)!.kind).toBe("person");
    db.deleteNode(p);
    expect(db.resolve("mahler")).toBeUndefined();
    expect(db.getNode(p)).toBeUndefined();
  });
});

describe("tags", () => {
  test("tag name is for display; the handle is what you type", () => {
    const { db } = fixture();
    const t = db.resolve("string_quartet")!;
    expect(t.kind).toBe("tag");
    expect(t.name).toBe("string quartet");
    expect(db.resolve("String Quartet")!.id).toBe(t.id); // normalises to the handle
  });
});

describe("links", () => {
  test("links are typed edges with a label; duplicates collapse", () => {
    const { db, work, q } = fixture();
    const mahler = db.createPerson({ name: "Mahler", handle: "mahler" });
    db.addLink({ type: "composed_by", onId: work, toId: mahler });
    db.addLink({ type: "composed_by", onId: work, toId: mahler }); // same edge, ignored
    db.addLink({ type: "dedicated_to", onId: work, toId: mahler, label: "in memoriam" });
    expect(() => db.db.run("INSERT INTO link(id, type, on_id, to_id) VALUES ('lnk_aaaaaaaaaaaa', 'composed_by', ?, ?)", [work, work])).toThrow(); // no self-links
    expect(q("SELECT type, label FROM link WHERE on_id = ? ORDER BY type", work)).toEqual([
      { type: "composed_by", label: null },
      { type: "dedicated_to", label: "in memoriam" },
    ]);
    expect(q("SELECT id FROM link")[0].id).toMatch(/^lnk_/);
  });
});

describe("span invariants", () => {
  test("one file, three contiguous spans, last to media end", () => {
    const { db, m1, m2, m3, media, q } = fixture();
    const f = media(3_000_000);
    const rec = db.createRec({ title: "r" });
    const ids = db.replaceRecSpans(rec, [
      { mediaId: f, startSample: 0, endSample: 1_000_000, compId: m1 },
      { mediaId: f, startSample: 1_000_000, endSample: 2_000_000, compId: m2 },
      { mediaId: f, startSample: 2_000_000, endSample: null, compId: m3 },
    ]);
    expect(ids).toHaveLength(3);
    expect(ids[0]).toMatch(/^spn_/);
    const iv = q("SELECT length_s, end_sample, name FROM span_interval WHERE rec_id = ? ORDER BY sort_order", rec);
    expect(iv.map((r) => r.end_sample)).toEqual([1_000_000, 2_000_000, 3_000_000]);
    expect(iv.map((r) => r.name)).toEqual(["I", "II", "III"]); // span.name is NULL; the comp's name shows through
    expect(iv[0].length_s).toBeCloseTo(22.6757, 3);
  });

  test("gap between spans on the same media is refused, transaction rolls back", () => {
    const { db, m1, m2, media, one } = fixture();
    const f = media(3_000_000);
    const rec = db.createRec({ title: "r" });
    expect(() =>
      db.replaceRecSpans(rec, [
        { mediaId: f, startSample: 0, endSample: 1_000_000, compId: m1 },
        { mediaId: f, startSample: 1_000_001, endSample: null, compId: m2 },
      ]),
    ).toThrow(/not contiguous/);
    expect(one("SELECT COUNT(*) AS n FROM span").n).toBe(0);
    expect(one("SELECT COUNT(*) AS n FROM node_v WHERE kind = 'span'").n).toBe(0);
  });

  test("a NULL-ended span cannot be followed on the same media", () => {
    const { db, m1, m2, media } = fixture();
    const f = media(3_000_000);
    const rec = db.createRec({ title: "r" });
    expect(() => db.replaceRecSpans(rec, [{ mediaId: f, endSample: null, compId: m1 }, { mediaId: f, startSample: 1_000_000, compId: m2 }])).toThrow(/not contiguous/);
  });

  test("interleaving media A, B, A is refused", () => {
    const { db, m1, m2, m3, media } = fixture();
    const a = media(2_000_000), b = media(2_000_000);
    const rec = db.createRec({ title: "r" });
    expect(() =>
      db.replaceRecSpans(rec, [
        { mediaId: a, startSample: 0, endSample: 1_000_000, compId: m1 },
        { mediaId: b, compId: m2 },
        { mediaId: a, startSample: 1_000_000, compId: m3 },
      ]),
    ).toThrow(/consecutive/);
  });

  test("a movement across two files: no constraint at the seam", () => {
    const { db, m1, m2, media, one } = fixture();
    const a = media(2_000_000), b = media(2_000_000);
    const rec = db.createRec({ title: "r" });
    db.replaceRecSpans(rec, [{ mediaId: a, compId: m1 }, { mediaId: b, startSample: 0, endSample: 500_000, compId: m1 }, { mediaId: b, startSample: 500_000, compId: m2 }]);
    const d = one("SELECT spans, files, length_s FROM rec_duration WHERE rec_id = ?", rec);
    expect(d.spans).toBe(3);
    expect(d.files).toBe(2);
    expect(d.length_s).toBeCloseTo(4_000_000 / 44100, 3);
  });

  test("two recs share one file back to back; overlap is refused", () => {
    const { db, work, media, one } = fixture();
    const f = media(4_000_000);
    const r1 = db.createRec({ title: "first" }), r2 = db.createRec({ title: "second" });
    db.replaceRecSpans(r1, [{ mediaId: f, startSample: 0, endSample: 2_000_000, compId: work }]);
    db.replaceRecSpans(r2, [{ mediaId: f, startSample: 2_000_000, endSample: null, compId: work }]);
    expect(one("SELECT COUNT(*) AS n FROM rec_comp WHERE comp_id = ?", work).n).toBe(2);
    expect(() => db.replaceRecSpans(r2, [{ mediaId: f, startSample: 1_999_999, endSample: null, compId: work }])).toThrow(/overlaps/);
    expect(() => db.replaceRecSpans(r1, [{ mediaId: f, startSample: 0, endSample: null, compId: work }])).toThrow(/overlaps/);
  });

  test("end beyond media duration; geometry immutable; middle delete refused; rec delete via deleteNode", () => {
    const { db, m1, m2, m3, media, one } = fixture();
    expect(() => db.replaceRecSpans(db.createRec({ title: "x" }), [{ mediaId: media(1000), endSample: 1001, compId: m1 }])).toThrow(/beyond media duration/);
    const f = media(3000);
    const rec = db.createRec({ title: "r" });
    const [, b, c] = db.replaceRecSpans(rec, [
      { mediaId: f, startSample: 0, endSample: 1000, compId: m1 },
      { mediaId: f, startSample: 1000, endSample: 2000, compId: m2 },
      { mediaId: f, startSample: 2000, compId: m3 },
    ]);
    expect(() => db.db.run("UPDATE span SET start_sample = 5 WHERE id = ?", [b])).toThrow(/immutable/);
    expect(() => db.db.run("UPDATE span SET sort_order = 'zz' WHERE id = ?", [b])).toThrow(/immutable/);
    db.db.run("UPDATE span SET comp_id = ? WHERE id = ?", [m1, b]);
    expect(() => db.db.run("DELETE FROM span WHERE id = ?", [b])).toThrow(/gap/);
    db.db.run("DELETE FROM span WHERE id = ?", [c]);
    expect(() => db.db.run("DELETE FROM rec WHERE id = ?", [rec])).toThrow(); // RESTRICT: spans still reference it
    db.deleteNode(rec); // the application-layer cascade
    expect(one("SELECT COUNT(*) AS n FROM span").n).toBe(0);
    expect(one("SELECT COUNT(*) AS n FROM node_v WHERE kind = 'span' OR id = ?", rec).n).toBe(0);
  });

  test("splitSpan cuts one span in two, keeps tags, renumbers", () => {
    const { db, work, m1, m2, media, q } = fixture();
    const f = media(2_000_000);
    const rec = db.createRec({ title: "r" });
    db.tagNode(rec, "live");
    const [only] = db.replaceRecSpans(rec, [{ mediaId: f, compId: work, tokens: ["attacca"] }]);
    const [first, second] = db.splitSpan(only, 800_000, { compId: m2, tokens: ["boundary_estimated"] });
    db.db.run("UPDATE span SET comp_id = ? WHERE id = ?", [m1, first]);
    const rows = q("SELECT sort_order, start_sample, end_sample, comp_id FROM span WHERE rec_id = ? ORDER BY sort_order", rec);
    expect(rows.map((r) => [r.start_sample, r.end_sample, r.comp_id])).toEqual([[0, 800_000, m1], [800_000, null, m2]]);
    expect(rows[0].sort_order < rows[1].sort_order).toBe(true);
    const tags = (id: string) => q("SELECT h.handle AS tag FROM node_tag nt JOIN handle h ON h.id = nt.tag_id WHERE nt.node_id = ? GROUP BY nt.tag_id ORDER BY 1", id).map((r) => r.tag);
    expect(tags(first)).toContain("attacca");
    expect(tags(first)).toContain("live"); // inherited from the rec
    expect(tags(second)).toContain("boundary_estimated");
    expect(() => db.splitSpan(second, 100, { compId: null })).toThrow(/outside span/);
  });

  test("span_for_comp: exact, within, superset", () => {
    const { db, work, m1, m2, m3, media, q } = fixture();
    const f = media(3000), g = media(3000);
    const split = db.createRec({ title: "split" }), unsplit = db.createRec({ title: "unsplit" });
    db.replaceRecSpans(split, [{ mediaId: f, startSample: 0, endSample: 1000, compId: m1 }, { mediaId: f, startSample: 1000, endSample: 2000, compId: m2 }, { mediaId: f, startSample: 2000, compId: m3 }]);
    db.replaceRecSpans(unsplit, [{ mediaId: g, compId: work }]);
    const rel = (comp: string) => q("SELECT rec_id, relation FROM span_for_comp WHERE comp_id = ? ORDER BY rec_id = ?, sort_order", comp, unsplit).map((r) => `${r.rec_id === split ? "split" : "unsplit"}:${r.relation}`);
    expect(rel(m2)).toEqual(["split:exact", "unsplit:superset"]);
    expect(rel(work)).toEqual(["split:within", "split:within", "split:within", "unsplit:exact"]);
  });
});

describe("search", () => {
  test("mahler solti: things know about the work they belong to and the music they perform", () => {
    const { db, work, m1, m2, m3, media } = fixture();
    const mahler = db.createPerson({ name: "Gustav Mahler", handle: "mahler" });
    const solti = db.createPerson({ name: "Georg Solti", handle: "solti" });
    const other = db.createPerson({ name: "Someone Else", handle: "someone" });
    db.addLink({ type: "composed_by", onId: work, toId: mahler });
    db.applyTokens(work, ["symphony", "key=D major", "composed=1902"]);
    db.applyTokens(m2, ["key=A minor"]);
    const rec = db.createRec({ title: "Solti", handle: "solti_work" });
    db.addLink({ type: "conducted_by", onId: rec, toId: solti });
    db.applyTokens(rec, ["live"]);
    db.replaceRecSpans(rec, [{ mediaId: media(2000), compId: m1 }, { mediaId: media(2000), compId: m2 }]);
    const rec2 = db.createRec({ title: "Other" });
    db.addLink({ type: "conducted_by", onId: rec2, toId: other });
    db.replaceRecSpans(rec2, [{ mediaId: media(2000), compId: work }]);

    const ids = (q: string, kind?: any) => search(db, q, kind).map((r) => r.id).sort();
    expect(ids("mahler", "rec").sort()).toEqual([rec, rec2].sort());          // via spans → comps → work → composer
    expect(ids("mahler solti")).toEqual([rec]);
    expect(ids("mahler -solti", "rec")).toEqual([rec2]);
    expect(ids("symphony", "comp").sort()).toEqual([work, m1, m2, m3].sort()); // movements inherit the work's tag
    expect(ids("orchestra", "rec").sort()).toEqual([rec, rec2].sort());        // implied by symphony, inherited by recs
    expect(ids("live")).toEqual([rec]);
    expect(ids(`key="D major"`, "comp").sort()).toEqual([work, m1, m3].sort());  // m2 overrides its key; m3 inherits
    expect(ids(`key="A minor"`, "comp")).toEqual([m2]);
    expect(ids("composed>=1900 composed<2000", "comp").length).toBe(4);          // work and all three movements inherit
    expect(ids("solti_work").sort()).toEqual([rec, solti].sort());              // the rec itself, and whoever is linked to it
    expect(ids("test_work", "rec").sort()).toEqual([rec, rec2].sort());         // recs know about the work
    expect(() => search(db, "nonexistent_thing")).toThrow(/unknown handle/);
  });
});
