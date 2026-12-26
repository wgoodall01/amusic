import { expect, test, type Page } from "@playwright/test";
import { L, withMusic } from "./music";

// The server for these tests never looks for speakers, so this is what it would say
type Status = { source: string; state: string; title: string | null; ours?: boolean };

const entry = ({ title, ours }: Status) => ({
  title,
  artist: "Solti, 1965",
  album: null,
  duration_ms: 242_000,
  track: ours
    ? {
        library_id: L.slice(1),
        id: "trk_1",
        rec_id: "rec_solti",
        rec_name: "Solti, 1965",
        comps: [{ id: "cmp_act", name: "Akt I", path: [{ id: "cmp_work", name: "Die Walküre" }] }],
      }
    : null,
});

function speaker(id: string, name: string, doing?: Status, grouped_to: string | null = null) {
  const status = {
    state: doing?.state ?? "stopped",
    source: doing?.source ?? "nothing",
    current: doing ? entry(doing) : null,
    index: doing?.source === "queue" ? 0 : null,
    position_ms: 60_000,
    can: ["play", "pause", "stop", "next", "seek", "jump"],
    group_volume: 20,
  };
  return {
    id: `sonos_${id}`,
    name,
    grouped_to,
    volume: 20,
    muted: false,
    can_group: true,
    status: grouped_to ? null : status,
  };
}

const tv = { source: "tv", state: "playing", title: null };
const other = { source: "queue", state: "paused", title: "Yesterday" };
const herd = { source: "queue", state: "playing", title: "Wes Herd", ours: true };

/** Returns what the players were told: which one, what to do, and the details. */
async function withPlayers(page: Page, players: ReturnType<typeof speaker>[]) {
  const told: unknown[][] = [];
  await page.route("**/api/v1/players**", (route) => {
    const request = route.request();
    const [id, verb] = new URL(request.url()).pathname.split("/players/")[1]?.split("/") ?? [];
    if (request.method() === "GET") {
      const current = players.find((player) => player.id === id)?.status?.current;
      return route.fulfill({
        json: verb === "queue" ? (current ? [current, current] : []) : players,
      });
    }
    told.push([id, verb ?? "update", request.postDataJSON()]);
    return route.fulfill({ status: 204 });
  });
  await withMusic(page);
  return told;
}

const play = (page: Page) =>
  page.getByRole("main").getByRole("button", { name: "Play", exact: true });
const panel = (page: Page) => page.getByRole("complementary", { name: "Player" });

test("music plays on a speaker that you choose once", async ({ page }) => {
  const told = await withPlayers(page, [speaker("den", "Den"), speaker("tv", "Lounge", tv)]);
  await page.goto(`${L}/cmp_work`);
  await play(page).click();
  await page.getByRole("dialog").getByRole("button", { name: "Den" }).click();
  await expect(panel(page)).toContainText("Nothing playing");
  const library_id = L.slice(1);
  const whole = { kind: "comp", comp_id: "cmp_work", rec_id: "rec_solti" };
  await expect
    .poll(() => told)
    .toEqual([["sonos_den", "play", { library_id, what: whole, when: "now" }]]);

  // A track plays the whole work, from there. So does a part, but it's added by itself
  told.length = 0;
  await page
    .getByTestId("track")
    .getByRole("button", { name: /^Kühlende/ })
    .click();
  await expect.poll(() => told.length).toBe(1);
  const more = page.getByRole("button", { name: "More about Szene 1" });
  await more.click();
  await page.getByRole("menuitem", { name: "Play", exact: true }).click();
  await expect.poll(() => told.length).toBe(2);
  await more.click();
  await page.getByRole("menuitem", { name: "Play next" }).click();
  await expect.poll(() => told.length).toBe(3);
  const part = { ...whole, comp_id: "cmp_scene" };
  expect(told.map(([, , body]) => body)).toEqual([
    { library_id, what: whole, when: "now", start_at: "trk_2" },
    { library_id, what: whole, when: "now", start_at: "cmp_scene" },
    { library_id, what: part, when: "next" },
  ]);
  // It isn't in this recording
  await page.getByRole("button", { name: "More about Szene 2" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Open"]);
  await page.keyboard.press("Escape");

  // Recordings, releases and composers play as a whole too
  told.length = 0;
  for (const place of ["rec_solti", "rel_ring", "tag_wagner"]) {
    await page.goto(`${L}/${place}`);
    await play(page).click();
    await expect.poll(() => told.length).toBe(1);
    const [, , body] = told.pop()!;
    expect(Object.values((body as { what: object }).what)).toContain(place);
  }
});

test("it asks before it interrupts something else", async ({ page }) => {
  const players = [speaker("tv", "Lounge", tv)];
  const told = await withPlayers(page, players);
  await page.goto(`${L}/rec_solti`);
  await play(page).click();
  await page.getByRole("dialog").getByRole("button", { name: "Lounge" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("It’s playing the TV.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toBeHidden();
  expect(told).toEqual([]);

  // Nothing can be added to a TV
  await page.getByRole("button", { name: "More about Wes Herd" }).click();
  await expect(page.getByRole("menuitem", { name: "Play next" })).toBeDisabled();
  await page.keyboard.press("Escape");

  players[0] = speaker("tv", "Lounge", other);
  await page.getByRole("button", { name: "Player" }).click();
  await expect(panel(page)).toContainText("From another app");
  await play(page).click();
  await expect(ask).toContainText("Its queue has 2 tracks from another app.");
  await ask.getByRole("button", { name: "Play" }).click();
  await expect.poll(() => told.length).toBe(1);
});

test("the panel controls the speaker and its group", async ({ page }) => {
  const players = [
    speaker("den", "Den", herd),
    speaker("hall", "Hall", undefined, "sonos_den"),
    speaker("tv", "Lounge", tv),
  ];
  const told = await withPlayers(page, players);
  await page.goto(`${L}/rec_solti`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByText("Den + Hall").click();
  await expect(panel(page).getByTestId("current")).toContainText("Wes Herd");
  await expect(page.getByTestId("track").first()).toHaveAttribute("data-on");

  await panel(page).getByRole("button", { name: "Pause" }).click();
  await panel(page).getByRole("button", { name: "Previous" }).click(); // A minute in, it starts over
  await panel(page).getByRole("list", { name: "Queue" }).getByRole("button").nth(1).click();
  await panel(page).getByRole("slider", { name: "Volume of the group" }).press("ArrowRight");
  await panel(page).getByRole("button", { name: "Volume of each room" }).click();
  await panel(page).getByRole("button", { name: "Mute Hall" }).click();
  await expect.poll(() => told.length).toBeGreaterThanOrEqual(5);
  const unique = [...new Set(told.map((command) => JSON.stringify(command)))].map((c) =>
    JSON.parse(c)
  );
  expect(unique).toEqual([
    ["sonos_den", "control", { kind: "pause" }],
    ["sonos_den", "control", { kind: "seek", position_ms: 0 }],
    ["sonos_den", "control", { kind: "jump", index: 1 }],
    ["sonos_den", "update", { group_volume: 21 }],
    ["sonos_hall", "update", { muted: true }],
  ]);

  // Leaving is harmless. Joining stops what it was playing
  told.length = 0;
  await panel(page).getByRole("button", { name: "Den + Hall" }).click();
  await panel(page).getByRole("checkbox", { name: "Hall" }).click();
  await expect.poll(() => told).toEqual([["sonos_hall", "update", { grouped_to: null }]]);
  await panel(page).getByRole("checkbox", { name: "Lounge" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Play along" }).click();
  await expect.poll(() => told[1]).toEqual(["sonos_tv", "update", { grouped_to: "sonos_den" }]);

  // It's there on every page, and after a refresh
  await page.goto("/library");
  await panel(page).getByRole("link", { name: "Die Walküre" }).click();
  await expect(page).toHaveURL(`${L}/cmp_work`);
  await panel(page).getByRole("button", { name: "Close the player" }).click();
  await expect(panel(page)).toBeHidden();
});

test("the volume doesn't jump back while the speaker catches up", async ({ page }) => {
  const players = [speaker("den", "Den", herd)];
  const told = await withPlayers(page, players);
  await page.goto(`${L}/cmp_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByRole("radio", { name: "Den" }).click();
  const slider = panel(page).getByRole("slider", { name: "Volume" });
  await expect(slider).toHaveValue("20");
  const thumb = (await slider.locator("..").boundingBox())!;
  const [x, y] = [thumb.x + thumb.width / 2, thumb.y + thumb.height / 2];
  await page.mouse.move(x, y);
  const began = Date.now();
  await page.mouse.down();
  await page.mouse.move(x + 60, y, { steps: 60 });
  await page.mouse.up();
  const wanted = Number(await slider.inputValue());
  expect(wanted).toBeGreaterThan(30);
  const seen = slider.evaluate(async (input: HTMLInputElement) => {
    const values = new Set<string>();
    for (const end = Date.now() + 5500; Date.now() < end;) {
      values.add(input.value);
      await new Promise(requestAnimationFrame);
    }
    return [...values];
  });
  await expect.poll(() => told.at(-1)).toEqual(["sonos_den", "update", { volume: wanted }]);
  // Not one for each step, but at least 50 ms apart
  expect(told.length).toBeLessThanOrEqual((Date.now() - began) / 50);
  // It answers with the old volume at first
  await page.waitForTimeout(1500);
  players[0]!.volume = wanted;
  expect(await seen).toEqual([String(wanted)]);
  // And from then on, it follows the speaker again
  players[0]!.volume = 5;
  await expect(slider).toHaveValue("5");
});

test("the rooms of a group and the group itself move together", async ({ page }) => {
  // The example in Sonos's documentation: from 13 to 27, it says 34 and 20, whose rounding is odd
  const players = [speaker("den", "Den", herd), speaker("hall", "Hall", undefined, "sonos_den")];
  players[0]!.volume = 22;
  players[0]!.status!.group_volume = 13;
  players[1]!.volume = 4;
  const told = await withPlayers(page, players);
  await page.goto(`${L}/cmp_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByRole("radio", { name: "Den" }).click();
  await panel(page).getByRole("button", { name: "Volume of each room" }).click();
  const slider = (name: string) => panel(page).getByRole("slider", { name, exact: true });
  const [group, den, hall] = ["the group", "Den", "Hall"].map((of) => slider(`Volume of ${of}`));
  const values = () => Promise.all([group, den, hall].map((one) => one!.inputValue()));
  await group!.focus();
  for (let n = 0; n < 14; n++) await page.keyboard.press("ArrowRight");
  expect(await values()).toEqual(["27", "35", "19"]);
  await expect.poll(() => told.at(-1)).toEqual(["sonos_den", "update", { group_volume: 27 }]);

  // To nothing and back, the difference returns
  await page.keyboard.press("Home");
  expect(await values()).toEqual(["0", "0", "0"]);
  for (let n = 0; n < 13; n++) await page.keyboard.press("ArrowRight");
  expect(await values()).toEqual(["13", "22", "4"]);
  await den!.focus();
  for (let n = 0; n < 10; n++) await page.keyboard.press("ArrowRight");
  expect(await values()).toEqual(["18", "32", "4"]);
  await expect.poll(() => told.at(-1)).toEqual(["sonos_den", "update", { volume: 32 }]);

  // What somebody else changes, it glides to
  const places = hall!.locator("..").evaluate(async (thumb) => {
    const seen = new Set<number>();
    for (const end = Date.now() + 6500; Date.now() < end;) {
      seen.add(Math.round(thumb.getBoundingClientRect().x));
      await new Promise(requestAnimationFrame);
    }
    return seen.size;
  });
  players[1]!.volume = 60;
  await expect(hall!).toHaveValue("60", { timeout: 6000 });
  expect(await places).toBeGreaterThan(4);
});

test("the panel can be made wider, and long names fit in it", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 1024 });
  const long = "Donaudampfschifffahrtsgesellschaft".repeat(4);
  await withPlayers(page, [
    speaker("den", long, { ...herd, title: long }),
    speaker("hall", `${long} 2`),
  ]);
  await page.goto(`${L}/cmp_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByRole("radio").first().click();
  const width = async () => Math.round((await panel(page).boundingBox())!.width);
  const fits = () =>
    panel(page).evaluate((aside) =>
      [aside, ...aside.querySelectorAll("*")].every(
        (el) => el.getBoundingClientRect().right <= window.innerWidth
      )
    );
  await expect(panel(page).getByTestId("current")).toContainText(long);
  expect(await width()).toBe(352);
  expect(await fits()).toBe(true);

  const handle = (await page.getByRole("separator").boundingBox())!;
  const x = handle.x + handle.width / 2;
  await page.mouse.move(x, 500);
  await page.mouse.down();
  await page.mouse.move(x - 100, 500, { steps: 5 });
  await page.mouse.up();
  await expect.poll(width).toBe(452);
  await page.reload();
  await expect.poll(width).toBe(452);

  // The page and the player scroll by themselves
  await page.setViewportSize({ width: 1366, height: 400 });
  const top = (test: string) =>
    page.locator(test).evaluate((el) => [Math.round(el.scrollTop), window.scrollY]);
  const main = "[data-scroll-restoration-id=page]";
  await page.mouse.move(1200, 200);
  for (let n = 0; n < 5; n++) await page.mouse.wheel(0, 500);
  await expect.poll(async () => (await top("aside"))[0]).toBeGreaterThan(0);
  expect(await top(main)).toEqual([0, 0]);
  await page.mouse.move(500, 200);
  await page.mouse.wheel(0, 100);
  await expect.poll(() => top(main)).toEqual([100, 0]);

  // Another page starts at its top, and Back returns to the same place
  await panel(page).getByRole("link", { name: "Solti, 1965" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await expect.poll(() => top(main)).toEqual([0, 0]);
  await page.goBack();
  await expect.poll(() => top(main)).toEqual([100, 0]);

  await panel(page).getByRole("button", { name: long }).first().click();
  await expect(panel(page).getByRole("radio")).toHaveCount(2);
  expect(await fits()).toBe(true);
});

test("a phone has a small player that opens", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 667 });
  const told = await withPlayers(page, [speaker("den", "Den", herd)]);
  await page.goto(`${L}/work`);
  await page.getByRole("link", { name: "Open the player" }).click();
  await panel(page).getByRole("radio", { name: "Den" }).click();
  await panel(page).getByRole("link", { name: "Solti, 1965" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await expect(panel(page)).toBeHidden();
  const small = page.getByRole("link", { name: "Open the player" });
  await expect(small).toHaveText("Wes HerdDen");
  await page.getByRole("button", { name: "Pause" }).click();
  await expect.poll(() => told).toEqual([["sonos_den", "control", { kind: "pause" }]]);

  // It's a page, so Back leaves it
  await small.click();
  await expect(page).toHaveURL("/player");
  await expect(small).toBeHidden();
  await page.goBack();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await small.click();
  await panel(page).getByRole("button", { name: "Close the player" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
});
