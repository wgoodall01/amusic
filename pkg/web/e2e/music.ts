import { expect, type Page } from "@playwright/test";
import { logIn } from "./user";

// There's no way to import music yet, so this is what the API would say
export const L = "/lib_01j5kq8x4v3nz9c0h2m6p7r8s0";
const tag = (id: string, kind: string | null, name: string, sort_name: string | null = null) => ({
  id: `tag_${id}`,
  kind,
  name,
  sort_name,
  notes: null,
});
const wagner = tag("wagner", "person", "Richard Wagner", "Wagner, Richard");
const opera = tag("opera", "type", "opera");
const said = (attr: string | null, of: object | null, value: string | null = null) => ({
  attr,
  tag: of,
  value,
  note: null,
});
const comp = (id: string, name: string, path: object[] = []) => ({
  id: `cmp_${id}`,
  name,
  path,
  taggings: path.length === 0 ? [said("composer", wagner), said("_composed", null, "1856")] : [],
  inherited: path.length === 0 ? [] : [said("composer", wagner), said("_composed", null, "1856")],
});
const work = comp("work", "Die Walküre");
const act = comp("act", "Akt I", [{ id: work.id, name: work.name }]);
const scene = comp("scene", "Szene 1", [...act.path, { id: act.id, name: act.name }]);
const rec = {
  id: "rec_solti",
  name: "Solti, 1965",
  comps: [work],
  taggings: [said("_recorded", null, "1965")],
  duration_ms: 3_723_000,
};
const ring = {
  id: "rel_ring",
  name: "Der Ring",
  taggings: [said("_artist", wagner), said("_released", null, "1967")],
};
const track = (id: string, title: string, comps: object[]) => ({
  id: `trk_${id}`,
  title,
  duration_ms: 242_000,
  comps,
});

const played = (id: string, name: string, duration_ms: number, tracks: object[]) => ({
  id,
  name,
  duration_ms,
  tracks,
});

const attr = (slug: string, name: string, kind: string, more: object = {}) => ({
  slug,
  name,
  kind,
  applies_to: ["comp"],
  tag_kinds: null,
  single: false,
  searchable: false,
  display_format: null,
  url_format: null,
  list_format: null,
  builtin: !slug.startsWith("_"),
  ...more,
});
const listed = (sort: number, format = "{}") => ({ list_format: { format, sort } });
const attrs = [
  attr("composer", "Composer", "tag", listed(0)),
  attr("eid_mb_work", "MusicBrainz Work", "text", { url_format: "https://example.com/work/{}" }),
  attr("_composed", "Composed", "date", listed(1)),
  attr("_nickname", "Nickname", "text"),
  attr("_catalog_no", "Catalog number", "text", { display_format: "Cat. {}" }),
  attr("_recorded", "Recorded", "date", listed(0)),
  attr("_artist", "Artist", "tag", listed(0)),
  attr("_released", "Released", "date", listed(1, "Out in {}")),
];

export async function withMusic(page: Page) {
  const asked: URL[] = [];
  const list = (records: object[], next_cursor: string | null = null) => ({ records, next_cursor });
  await page.route(`**/api/v1/libraries${L}{,/**}`, (route) => {
    const url = new URL(route.request().url());
    asked.push(url);
    const q = url.searchParams.get("q") ?? "";
    const has = <T extends { name: string }>(all: T[]) =>
      all.filter(({ name }) => name.toLowerCase().includes(q.toLowerCase()));
    const answers: Record<string, () => object> = {
      "": () => ({
        id: L.slice(1),
        library: { name: "Opera", created_at: "2026-12-25T00:00:00Z", forked_from: null },
        problem: null,
      }),
      "/config": () => ({ attrs }),
      "/comps/search": () => {
        if (q) return list(has([work, act, scene]));
        const second = url.searchParams.get("cursor") === "more";
        return second ? list([comp("last", "Parsifal")]) : list([work], "more");
      },
      "/comps/cmp_work": () => ({
        ...work,
        notes: null,
        taggings: [
          ...work.taggings,
          said("eid_mb_work", null, "a b"),
          said("_catalog_no", null, "WWV 86B"),
          said(null, opera),
        ],
        parts: [
          {
            id: act.id,
            name: act.name,
            taggings: [said("_nickname", null, "Sturm")],
            parts: [
              { id: scene.id, name: scene.name, taggings: [said(null, opera)], parts: [] },
              { id: "cmp_two", name: "Szene 2", taggings: [], parts: [] },
            ],
          },
          { id: "cmp_act2", name: "Akt II", taggings: [], parts: [] },
        ],
        recs: [
          played("rec_solti", "Solti, 1965", 3_723_000, [
            { ...track("1", "Wes Herd", []), comp_ids: ["cmp_scene"] },
            { ...track("2", "Kühlende", []), comp_ids: ["cmp_scene"] },
          ]),
          played("rec_part", "Böhm, 1967", 242_000, [
            { ...track("4", "Akt II", []), comp_ids: ["cmp_act2"] },
          ]),
        ],
      }),
      "/comps/cmp_scene": () => ({ ...scene, notes: null, parts: [], recs: [] }),
      "/recs/search": () => list([rec]),
      "/recs/rec_solti": () => ({
        ...rec,
        notes: null,
        releases: [{ id: ring.id, name: ring.name, notes: null }],
        tracks: [
          track("1", "Wes Herd", [scene]),
          track("2", "Kühlende", [scene]),
          track("3", "Applause", []),
        ],
      }),
      "/releases/search": () => list(has([ring])),
      "/releases/rel_ring": () => ({
        ...ring,
        notes: null,
        recs: [rec],
      }),
      "/tags/search": () => {
        const kind = url.searchParams.get("kind");
        const all = has([wagner, opera, tag("live", null, "live")]);
        const found = all.filter((t) => kind === null || (t.kind ?? "") === kind);
        const composers = url.searchParams.get("attr") === "composer";
        return list(
          found
            .filter((t) => !composers || t === wagner)
            .map((t) => ({ ...t, taggings: [], uses: 1 }))
        );
      },
      "/tags/tag_live": () => ({
        ...tag("live", null, "live"),
        taggings: [],
        implies: [],
        implied_by: [],
        uses: [],
      }),
      "/tags/tag_wagner": () => ({
        ...wagner,
        taggings: [],
        implies: [],
        implied_by: [],
        uses: [
          { on: "comp", attr: "composer", count: 1 },
          { on: "release", attr: "_artist", count: 1 },
        ],
      }),
    };
    const answer = answers[url.pathname.split(L)[1]!];
    return answer
      ? route.fulfill({ json: answer() })
      : route.fulfill({ status: 404, json: { error: "No such composition" } });
  });
  await logIn(page);
  await expect(page.getByRole("heading", { name: "Libraries" })).toBeVisible();
  return asked;
}
