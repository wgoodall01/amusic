import { expect, type Page } from "@playwright/test";
import { logIn } from "./user";

// There's no way to import music yet, so this is what the API would say
export const L = "/lib_01j5kq8x4v3nz9c0h2m6p7r8s0";
const tag = (id: string, kind: string | null, name: string, sort_name: string | null = null) => ({
  id: `tag_${id}`,
  kind,
  name,
  sort_name,
  inheritable: true,
  notes: null,
});
const wagner = tag("wagner", "person", "Richard Wagner", "Wagner, Richard");
const opera = tag("opera", "type", "opera");
const live = tag("live", "variant", "live");
const said = (attr: string | null, of: object | null, value: string | null = null) => ({
  attr,
  tag: of,
  value,
  note: null,
});
const aWork = (id: string, name: string, path: object[] = []) => ({
  id: `wrk_${id}`,
  name,
  path,
  taggings: path.length === 0 ? [said("composer", wagner), said("_composed", null, "1856")] : [],
  inherited: path.length === 0 ? [] : [said("composer", wagner), said("_composed", null, "1856")],
});
const work = aWork("work", "Die Walküre");
const act = aWork("act", "Akt I", [{ id: work.id, name: work.name }]);
const scene = aWork("scene", "Szene 1", [...act.path, { id: act.id, name: act.name }]);
const aRec = (id: string, name: string, by: string, taggings: object[], path: object[] = []) => ({
  id: `rec_${id}`,
  name,
  by,
  path,
  taggings,
  kind: "set",
  title: null as string | null,
  duration_ms: 3_723_000,
});
const ring = aRec("ring", "Der Ring", "", [
  said("_album_artist", wagner),
  said("_released", null, "1967"),
]);
const rec = aRec(
  "solti",
  "Die Walküre",
  "Solti, 1965",
  [said("_recorded", null, "1965")],
  [{ id: ring.id, name: ring.name }]
);
const track = (id: string, title: string, works: { name: string }[], by = rec.by) => ({
  ...aRec(id, works[0]?.name ?? title, by, []),
  kind: "track",
  title,
  duration_ms: 242_000,
  works,
  parts: [],
});
const tracks = [
  track("1", "Wes Herd", [scene]),
  track("2", "Kühlende", [scene]),
  track("3", "Applause", []),
];
const missing = {
  ...track("missing", "", [], ""),
  kind: "missing_track",
  name: "Feuerzauber",
  title: null,
  duration_ms: null,
};

const played = (id: string, name: string, duration_ms: number, tracks: object[]) => ({
  id,
  name,
  variants: [] as object[],
  path: rec.path,
  duration_ms,
  tracks,
});

const attr = (slug: string, name: string, kind: string, more: object = {}) => ({
  slug,
  name,
  kind,
  applies_to: ["work"],
  tag_kinds: null,
  single: false,
  searchable: false,
  inheritable: true,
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
  attr("_album_artist", "Album artist", "tag", listed(0)),
  attr("_released", "Released", "date", listed(1, "Out in {}")),
];

export async function withMusic(page: Page) {
  const asked: URL[] = [];
  const list = (records: object[], next_cursor: string | null = null) => ({ records, next_cursor });
  await page.route(`**/api/v1/library${L}{,/**}`, (route) => {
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
      "/work/search": () => {
        if (q) return list(has([work, act, scene]));
        const second = url.searchParams.get("cursor") === "more";
        return second ? list([aWork("last", "Parsifal")]) : list([work], "more");
      },
      "/work/wrk_work": () => ({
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
              { id: "wrk_two", name: "Szene 2", taggings: [], parts: [] },
            ],
          },
          { id: "wrk_act2", name: "Akt II", taggings: [], parts: [] },
        ],
        recs: [
          played("rec_solti", "Solti, 1965", 3_723_000, [
            { ...track("1", "Wes Herd", []), work_ids: ["wrk_scene"] },
            { ...track("2", "Kühlende", []), work_ids: ["wrk_scene"] },
          ]),
          {
            ...played("rec_part", "Böhm, 1967", 242_000, [
              { ...track("4", "Akt II", []), work_ids: ["wrk_act2"] },
            ]),
            variants: [live],
          },
        ],
      }),
      "/work/wrk_scene": () => ({ ...scene, notes: null, parts: [], recs: [] }),
      "/rec/search": () => list(has(q ? [ring, rec] : [ring])),
      "/rec/rec_solti": () => ({
        ...rec,
        notes: null,
        inherited: [said("_released", null, "1967")],
        works: [work],
        parts: tracks,
      }),
      "/rec/rec_ring": () => ({
        ...ring,
        notes: null,
        inherited: [],
        works: [work, aWork("last", "Parsifal")],
        parts: [
          { ...rec, works: [work], parts: tracks },
          missing,
          track("4", "Vorspiel", [aWork("last", "Parsifal")], "Knappertsbusch, 1951"),
        ],
      }),
      "/rec/rec_missing": () => ({
        ...missing,
        path: [{ id: ring.id, name: ring.name }],
        notes: null,
        inherited: [],
      }),
      "/rec/rec_4": () => ({
        ...track("4", "Vorspiel", [aWork("last", "Parsifal")], "Knappertsbusch, 1951"),
        path: rec.path,
        notes: null,
        inherited: [],
      }),
      "/tag/search": () => {
        const kind = url.searchParams.get("kind");
        const all = has([wagner, opera, live, tag("christmas", null, "christmas")]);
        const found = all.filter((t) => kind === null || (t.kind ?? "") === kind);
        const composers = url.searchParams.get("attr") === "composer";
        return list(
          found
            .filter((t) => !composers || t === wagner)
            .map((t) => ({ ...t, taggings: [], uses: 1 }))
        );
      },
      "/tag/tag_live": () => ({
        ...live,
        taggings: [],
        implies: [],
        implied_by: [],
        uses: [{ on: "rec", attr: null, count: 1 }],
      }),
      "/tag/tag_wagner": () => ({
        ...wagner,
        taggings: [],
        implies: [],
        implied_by: [],
        uses: [
          { on: "work", attr: "composer", count: 2 },
          { on: "rec", attr: "_album_artist", count: 1 },
        ],
      }),
    };
    const place = url.pathname.split(L)[1]!;
    // The same for all, but for what doesn't suit its kind
    const related = () => ({
      works: place.startsWith("/rec/") ? [{ ...work, rec_id: "rec_solti" }] : [],
      recs: place.startsWith("/work/")
        ? [
            {
              id: "rec_solti",
              name: "Solti, 1965",
              path: [...rec.path, { id: rec.id, name: rec.name }],
            },
            { id: "rec_part", name: "Böhm, 1967", path: [] },
          ]
        : [],
      composers: [wagner],
      artists: [],
    });
    const answer = place.endsWith("/related") ? related : answers[place];
    return answer
      ? route.fulfill({ json: answer() })
      : route.fulfill({ status: 404, json: { error: "No such work" } });
  });
  await logIn(page);
  await expect(page.getByRole("heading", { name: "Libraries" })).toBeVisible();
  return asked;
}
