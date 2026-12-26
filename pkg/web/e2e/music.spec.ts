import { expect, test, type Page } from "@playwright/test";
import { logIn } from "./user";

// There's no way to import music yet, so this is what the API would say
const L = "/lib_01j5kq8x4v3nz9c0h2m6p7r8s0";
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

async function withMusic(page: Page) {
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

const links = (page: Page, list: string) =>
  page.getByRole("list", { name: list }).getByRole("link");

test("works are listed and searched", async ({ page }) => {
  await withMusic(page);
  await page.goto(`${L}/work`);
  // The second page comes by itself
  await expect(links(page, "Works")).toHaveText([/Die Walküre/, /Parsifal/]);

  const search = page.getByRole("searchbox");
  await search.fill("szene");
  await expect(links(page, "Works")).toHaveText([/Szene 1.*Die Walküre › Akt I/]);
  await expect(page).toHaveURL(`${L}/work?q=szene`);

  await links(page, "Works").click();
  await expect(page).toHaveURL(`${L}/cmp_scene`);
  await page.goBack();
  await expect(search).toHaveValue("szene");
  await page.getByRole("link", { name: "Works" }).click();
  await expect(search).toHaveValue("");
  await expect(links(page, "Works")).toHaveCount(2);

  await search.fill("9");
  await expect(page.getByText("Nothing found.")).toBeVisible();
});

test("a work leads to its parts and recordings", async ({ page }) => {
  const asked = await withMusic(page);
  await page.goto(`${L}/cmp_work`);
  await expect(page.getByRole("main")).toContainText("WWV 86B");
  await expect(page.getByRole("main")).toContainText("Cat. WWV 86B");
  const external = page.getByRole("list", { name: "Links" }).getByRole("link");
  await expect(external).toHaveText(["MusicBrainz Work"]);
  await expect(external).toHaveAttribute("href", "https://example.com/work/a%20b");
  // Every part at once, with what isn't true of the whole work
  const parts = page.getByRole("list", { name: "Parts" });
  await expect(parts.getByRole("listitem")).toHaveText([
    "1Akt INicknameSturmSzene 1operaWes Herd4:02Kühlende4:02Szene 2",
    "Szene 1operaWes Herd4:02Kühlende4:02",
    "Wes Herd4:02",
    "Kühlende4:02",
    "Szene 2",
    "2Akt II",
  ]);
  const missing = parts.locator("[data-missing]");
  await expect(missing).toHaveText(["Szene 2", "Akt II"]);

  // Another recording has other tracks
  const recs = page.getByRole("radiogroup", { name: "Recordings" });
  await expect(recs.getByRole("radio")).toHaveCount(2);
  await expect(recs).toContainText("Solti, 19651:02:03 · 2 tracks");
  await expect(recs.getByRole("radio", { name: "Solti" })).toBeChecked();
  await recs.getByText("Böhm, 1967").click();
  await expect(recs).toContainText("4:02 · 1 track");
  await expect(parts.getByTestId("track")).toHaveText(["Akt II4:02"]);
  await expect(missing).toHaveText(["Akt INicknameSturm", "Szene 1opera", "Szene 2"]);
  await expect(page).toHaveURL(`${L}/cmp_work`);
  await parts.getByRole("button", { name: "More about Szene 1" }).click();
  await page.getByRole("menuitem", { name: "Open" }).click();
  await expect(page).toHaveURL(`${L}/cmp_scene`);
  await page.goBack();
  await expect(recs.getByRole("radio", { name: "Böhm" })).toBeChecked();

  await recs.getByRole("button", { name: "More about Solti, 1965" }).click();
  await page.getByRole("menuitem", { name: "Open" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await expect(page.getByRole("heading", { name: "Solti, 1965" })).toBeVisible();
  await expect(page.getByRole("main")).toContainText("Der Ring");
  await expect(page.getByRole("list", { name: "Tracks" }).getByRole("listitem")).toHaveText([
    /1Wes HerdAkt I › Szene 14:02/,
    /2KühlendeAkt I › Szene 14:02/,
    /3Applause4:02/,
  ]);

  // The address has no other id than the library's and its own, and the page says where it is
  asked.length = 0;
  await expect(links(page, "Tracks")).toHaveCount(0);
  await page.goto(`${L}/cmp_scene`);
  await expect(page.getByLabel("breadcrumb").getByRole("link")).toHaveText([
    "Die Walküre",
    "Akt I",
  ]);
  await expect(page.getByRole("main")).toContainText("Richard Wagner");
  const comps = asked.filter((url) => url.pathname.includes("/comps/"));
  expect(comps).toHaveLength(1);
  await page.getByLabel("breadcrumb").getByRole("link", { name: "Die Walküre" }).click();
  await expect(page).toHaveURL(`${L}/cmp_work`);
  await expect(recs.getByRole("radio", { name: "Solti" })).toBeChecked();
});

test("releases are listed, and lead to what is on them", async ({ page }) => {
  await withMusic(page);
  await page.goto(L);
  await page.getByRole("link", { name: "Releases" }).click();
  await expect(links(page, "Releases")).toHaveText([/Der RingRichard Wagner · Out in 1967/]);
  await page.getByRole("searchbox").fill("tosca");
  await expect(page.getByText("Nothing found.")).toBeVisible();
  await page.getByRole("searchbox").fill("ring");

  await links(page, "Releases").click();
  await expect(page).toHaveURL(`${L}/rel_ring`);
  await expect(links(page, "Recordings")).toHaveText([/1Die WalküreSolti, 19651:02:03/]);
  await links(page, "Recordings").click();
  await page.getByRole("main").getByRole("link", { name: "Der Ring" }).click();
  await expect(page).toHaveURL(`${L}/rel_ring`);

  await page.getByRole("main").getByRole("link", { name: "Richard Wagner" }).click();
  await expect(page.getByRole("heading", { name: "Releases as artist" })).toBeVisible();
  await expect(page.getByRole("main").getByRole("link", { name: "Der Ring" })).toBeVisible();
});

test("composers and tags lead to what has them", async ({ page }) => {
  await withMusic(page);
  await page.goto(`${L}/composer`);
  await expect(links(page, "Composers")).toHaveText([/Wagner, Richard1 work$/]);
  await links(page, "Composers").click();
  await expect(page).toHaveURL(`${L}/tag_wagner`);
  await expect(page.getByRole("heading", { name: "Works as composer" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Die Walküre" })).toBeVisible();

  await page.getByRole("link", { name: "Tags" }).click();
  await expect(page.getByRole("heading", { level: 2 })).toHaveText(["Types", "Other", "People"]);
  await page.getByRole("searchbox").fill("oper");
  await expect(page.getByRole("heading", { level: 2 })).toHaveText(["Types"]);
});

test("an id that isn't there says so", async ({ page }) => {
  await withMusic(page);
  await page.goto(`${L}/cmp_nope`);
  await expect(page.getByRole("alert")).toHaveText("No such composition");
  await page.goto(`${L}/xyz_nope`);
  await expect(page.getByText("There is no such page.")).toBeVisible();
});

test("a phone has a bar along the bottom", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 667 });
  const phone = await page.context().newCDPSession(page);
  await phone.send("Emulation.setSafeAreaInsetsOverride", { insets: { bottom: 34 } });
  await withMusic(page);
  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("button", { name: "Account" })).toBeVisible();

  for (const path of ["/tag", "/cmp_work", "/rec_solti", "/rel_ring", "/tag_wagner"]) {
    await page.goto(L + path);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    // Nothing is wider than the screen, and the bar is at its bottom, however far down the page is
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
    const bar = (await nav.boundingBox())!;
    expect(bar.y + bar.height).toBe(667);
    const link = (await nav.getByRole("link", { name: "Releases" }).boundingBox())!;
    expect(link.y + link.height).toBeLessThanOrEqual(667 - 34);
  }
  await expect(nav.getByRole("link")).toHaveText(["Composers", "Works", "Releases", "Tags"]);
  await nav.getByRole("button", { name: "More" }).click();
  await expect(page.getByRole("menuitem")).toHaveText([
    "Libraries",
    "Profile",
    "Library Setup",
    "Settings",
    "Log out",
  ]);
  await page.getByRole("menuitem", { name: "Settings" }).click();
  await expect(page).toHaveURL("/settings/user");
  await expect(nav.getByRole("link")).toHaveText(["Composers", "Works", "Releases", "Tags"]);
});

test("a page says what kind of thing it's about", async ({ page }) => {
  await withMusic(page);
  const kinds = {
    cmp_work: "Work",
    cmp_scene: "Work part",
    rec_solti: "Recording",
    rel_ring: "Release",
    tag_wagner: "Person",
    tag_live: "Tag",
  };
  for (const [id, kind] of Object.entries(kinds)) {
    await page.goto(`${L}/${id}`);
    await expect(page.getByRole("main").locator("header p"), id).toHaveText(kind);
  }
});
