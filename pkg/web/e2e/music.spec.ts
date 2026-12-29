import { expect, test, type Page } from "@playwright/test";
import { L, withMusic } from "./music";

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
  await expect(page).toHaveURL(`${L}/wrk_scene`);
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
  await page.goto(`${L}/wrk_work`);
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
  await expect(recs).toContainText("Solti, 1965Der Ring1:02:03 · 2 tracks");
  await expect(recs.getByRole("radio", { name: "Solti" })).toBeChecked();
  await expect(recs).toContainText("Böhm, 1967live · Akt IIDer Ring4:02"); // Which version it is
  await recs.getByText("Böhm, 1967").click();
  await expect(recs).toContainText("4:02 · 1 track");
  await expect(parts.getByTestId("track")).toHaveText(["Akt II4:02"]);
  await expect(missing).toHaveText(["Akt INicknameSturm", "Szene 1opera", "Szene 2"]);
  await expect(page).toHaveURL(`${L}/wrk_work`);
  await parts.getByRole("button", { name: "More about Szene 1" }).click();
  await page.getByRole("menuitem", { name: "Open" }).click();
  await expect(page).toHaveURL(`${L}/wrk_scene`);
  await page.goBack();
  await expect(recs.getByRole("radio", { name: "Böhm" })).toBeChecked();

  await recs.getByRole("button", { name: "More about Solti, 1965" }).click();
  await page.getByRole("menuitem", { name: "Open" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await expect(page.getByRole("heading", { name: "Die Walküre" })).toBeVisible();
  await expect(page.getByRole("main")).toContainText("Der Ring");
  await expect(page.getByRole("list", { name: "Tracks" }).getByRole("listitem")).toHaveText([
    /1Wes HerdAkt I › Szene 14:02/,
    /2KühlendeAkt I › Szene 14:02/,
    /3Applause4:02/,
  ]);

  // The address has no other id than the library's and its own, and the page says where it is
  asked.length = 0;
  await expect(links(page, "Tracks")).toHaveCount(0);
  await page.goto(`${L}/wrk_scene`);
  await expect(page.getByRole("list", { name: "in", exact: true }).getByRole("link")).toHaveText([
    "Die Walküre",
    "Akt I",
  ]);
  await expect(page.getByRole("main")).toContainText("Richard Wagner");
  const works = asked.filter((url) => url.pathname.includes("/work/"));
  expect(works).toHaveLength(1);
  await page
    .getByRole("list", { name: "in", exact: true })
    .getByRole("link", { name: "Die Walküre" })
    .click();
  await expect(page).toHaveURL(`${L}/wrk_work`);
  await expect(recs.getByRole("radio", { name: "Solti" })).toBeChecked();
});

test("recordings are listed, and lead to what is in them", async ({ page }) => {
  await withMusic(page);
  await page.goto(L);
  await page.getByRole("link", { name: "Recordings" }).click();
  await expect(links(page, "Recordings")).toHaveText([/Der RingRichard Wagner · Out in 1967/]);
  await page.getByRole("searchbox").fill("tosca");
  await expect(page.getByText("Nothing found.")).toBeVisible();
  // Something in it can be found too, and says where it is
  await page.getByRole("searchbox").fill("die walk");
  await expect(links(page, "Recordings")).toHaveText([/Die WalküreSolti, 1965 · Der Ring1:02:03/]);
  await page.getByRole("searchbox").fill("ring");
  await expect(links(page, "Recordings")).toHaveText([/^Der Ring/]);

  await links(page, "Recordings").click();
  await expect(page).toHaveURL(`${L}/rec_ring`);
  // The numbers go on through its parts. A track says who plays, if it's somebody else
  const inside = page.getByRole("list", { name: "Tracks" });
  await expect(inside.getByRole("heading")).toHaveText(["Die WalküreSolti, 1965"]);
  await expect(inside.getByTestId("track")).toHaveText([
    /1Wes HerdAkt I › Szene 14:02/,
    /2KühlendeAkt I › Szene 14:02/,
    /3Applause4:02/,
    /^4FeuerzauberMissing$/,
    /5VorspielParsifal · Knappertsbusch, 19514:02/,
  ]);
  await inside.getByRole("button", { name: "More about Die Walküre" }).click();
  await page.getByRole("menuitem", { name: "Go to Recording" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await expect(page.getByRole("main")).toContainText("1967"); // From what it's in
  await page
    .getByRole("list", { name: "in", exact: true })
    .getByRole("link", { name: "Der Ring" })
    .click();
  await expect(page).toHaveURL(`${L}/rec_ring`);

  await page.getByRole("main").getByRole("link", { name: "Richard Wagner" }).click();
  await expect(page.getByRole("heading", { name: "Recordings as album artist" })).toBeVisible();
  await expect(page.getByRole("main").getByRole("link", { name: "Der Ring" })).toBeVisible();

  // A track has a page too
  await page.goto(`${L}/rec_ring`);
  await inside.getByRole("button", { name: "More about Vorspiel" }).click();
  await page.getByRole("menuitem", { name: "Go to Recording" }).click();
  await expect(page).toHaveURL(`${L}/rec_4`);
  await expect(page.getByTestId("track")).toHaveText([/1Vorspiel/]);
  await page.getByRole("list", { name: "of" }).getByRole("link", { name: "Parsifal" }).click();
  await expect(page).toHaveURL(`${L}/wrk_last`);
});

test("a missing track can't be played", async ({ page }) => {
  await withMusic(page);
  await page.goto(`${L}/rec_ring`);
  const track = (name: string) => page.getByTestId("track").filter({ hasText: name });
  await expect(track("Vorspiel").getByRole("button", { name: "Vorspiel" })).toHaveCount(2);
  await expect(track("Feuerzauber").getByRole("button")).toHaveCount(1); // Only the menu
  await track("Feuerzauber").getByRole("button").click();
  await expect(page.getByRole("menuitem", { name: "Play next" })).toHaveCount(0);
  await page.getByRole("menuitem", { name: "Go to Recording" }).click();
  await expect(page).toHaveURL(`${L}/rec_missing`);
  await expect(page.getByRole("heading", { name: "Feuerzauber" })).toBeVisible();
  await expect(page.getByRole("main")).toContainText("Missing");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toHaveCount(0);
});

test("composers and tags lead to what has them", async ({ page }) => {
  await withMusic(page);
  await page.goto(`${L}/composer`);
  await expect(links(page, "Composers")).toHaveText([/Wagner, Richard1 work$/]);
  await links(page, "Composers").click();
  await expect(page).toHaveURL(`${L}/tag_wagner`);
  await expect(page.getByRole("heading", { name: "Works as composer" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Die Walküre" })).toBeVisible();
  // The rest comes when it's asked for
  await expect(page.getByRole("link", { name: "Parsifal" })).toHaveCount(0);
  await page.getByRole("button", { name: "Show all 2 works" }).click();
  await expect(page.getByRole("link", { name: "Parsifal" })).toBeVisible();
  await expect(page.getByRole("button", { name: /^Show all/ })).toHaveCount(0);

  await page.getByRole("link", { name: "Tags" }).click();
  await expect(page.getByRole("heading", { level: 2 })).toHaveText([
    "Types",
    "Variants",
    "Other",
    "People",
  ]);
  await page.getByRole("searchbox").fill("oper");
  await expect(page.getByRole("heading", { level: 2 })).toHaveText(["Types"]);
});

test("an id that isn't there says so", async ({ page }) => {
  await withMusic(page);
  await page.goto(`${L}/wrk_nope`);
  await expect(page.getByRole("alert")).toHaveText("No such work");
  await page.goto(`${L}/xyz_nope`);
  await expect(page.getByText("There is no such page.")).toBeVisible();
});

test("a phone has a bar along the bottom", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 667 });
  const phone = await page.context().newCDPSession(page);
  await phone.send("Emulation.setSafeAreaInsetsOverride", { insets: { bottom: 34 } });
  await withMusic(page);
  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("link", { name: "Menu" })).toBeVisible();

  for (const path of ["/tag", "/wrk_work", "/rec_solti", "/rec_ring", "/tag_wagner"]) {
    await page.goto(L + path);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    // Nothing is wider than the screen, and the bar is at its bottom, however far down the page is
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
    const bar = (await nav.boundingBox())!;
    expect(bar.y + bar.height).toBe(667);
    const link = (await nav.getByRole("link", { name: "Recordings" }).boundingBox())!;
    expect(link.y + link.height).toBeLessThanOrEqual(667 - 34);
  }
  // The last is the logo
  const links = ["Composers", "Works", "Recordings", "Tags", ""];
  await expect(nav.getByRole("link")).toHaveText(links);
  await nav.getByRole("link", { name: "Menu" }).click();
  await expect(page).toHaveURL("/library");
  await page.getByRole("main").getByRole("link", { name: "Server Settings" }).click();
  await expect(page).toHaveURL("/settings/user");
  await expect(nav.getByRole("link")).toHaveText(links);
});

test("a page says what kind of thing it's about", async ({ page }) => {
  await withMusic(page);
  const kinds = {
    wrk_work: "Work",
    wrk_scene: "Work part·in Die WalküreAkt I",
    rec_solti: "Recording·of Die Walküre,in Der Ring",
    rec_ring: "Recording", // Of several works
    rec_4: "Track·of Parsifal,in Der Ring",
    tag_wagner: "Person",
    tag_live: "Variant",
  };
  // It's always one line, and no wider than the screen
  await page.setViewportSize({ width: 375, height: 667 });
  for (const [id, text] of Object.entries(kinds)) {
    await page.goto(`${L}/${id}`);
    const line = page.getByRole("main").locator("header p").locator("..");
    await expect(line, id).toHaveText(text.replaceAll(/(in|of) /g, "$1"));
    expect((await line.boundingBox())!.height, id).toBeLessThan(32);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
  }
});

test("the menu of every work and recording leads to what it has to do with", async ({ page }) => {
  await withMusic(page);
  const item = (name: string | RegExp) => page.getByRole("menuitem", { name });
  const open = (name: string) =>
    page
      .getByRole("main")
      .getByRole("button", { name: `More about ${name}`, exact: true })
      .click();

  // A work has several recordings, so they're in a menu of their own
  await page.goto(`${L}/work`);
  await open("Die Walküre");
  await expect(item("Go to Composer")).toBeEnabled();
  await expect(item("Go to Artist")).toBeDisabled();
  await expect(item("Go to Work")).toBeEnabled();
  await item("Go to Recording").click();
  await expect(item(/^Böhm/)).toBeVisible();
  await item(/^Solti, 1965.*Der Ring › Die Walküre/).click();
  await expect(page).toHaveURL(/rec_solti$/);

  // A track, and then a part of a work
  await open("Wes Herd");
  await item("Go to Work").click();
  await expect(page).toHaveURL(/wrk_work$/);
  await open("Szene 1");
  await item("Go to Work").click(); // Its own page, though it's part of another
  await expect(page).toHaveURL(/wrk_scene$/);
  await page.goBack();
  await open("playing this");
  await expect(item("Go to Composer")).toBeEnabled();
  await expect(item("Go to Work")).toHaveCount(0); // We're there
  await item("Go to Composer").click();
  await expect(page).toHaveURL(/tag_wagner$/);

  // It doesn't lead to where we are
  await open("Die Walküre");
  await expect(item("Go to Recording")).toBeEnabled();
  await expect(item("Go to Composer")).toBeDisabled();
  await page.keyboard.press("Escape");
  await page.goto(`${L}/rec`);
  await open("Der Ring");
  await item("Go to Recording").click();
  await expect(page).toHaveURL(/rec_ring$/);
  await open("playing this");
  await expect(item("Go to Recording")).toHaveCount(0);
  await item("Go to Work").click();
  await expect(page).toHaveURL(/wrk_work$/);
});
