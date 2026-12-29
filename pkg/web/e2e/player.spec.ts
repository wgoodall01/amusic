import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { createServer, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { L, withMusic } from "./music";

// The server for these tests never looks for speakers, so this is what it would say
type Status = { source: string; transport: string; title: string | null; ours?: boolean };

const entry = ({ title, ours }: Status) => ({
  title,
  artist: "Solti, 1965",
  album: null,
  duration_ms: 242_000,
  track: ours
    ? {
        library_id: L.slice(1),
        id: "rec_1",
        rec_id: "rec_solti",
        rec_name: "Solti, 1965",
        path: [{ id: "rec_solti", name: "Der Ring" }],
        works: [{ id: "wrk_act", name: "Akt I", path: [{ id: "wrk_work", name: "Die Walküre" }] }],
      }
    : null,
});

function speaker(id: string, name: string, doing?: Status, leader_id: string | null = null) {
  const now = {
    transport: doing?.transport ?? "stopped",
    source: doing?.source ?? "nothing",
    current: doing ? entry(doing) : null,
    index: doing?.source === "queue" ? 0 : null,
    position_ms: 60_000,
    can: ["play", "pause", "stop", "next", "seek", "jump"],
  };
  return {
    id: `sonos_${id}`,
    name,
    icon: id === "tv" ? "soundbar" : id === "porch" ? "portable" : "speaker",
    protocol_id: "sonos",
    groupable: "same_protocol",
    battery: id === "porch" ? { percent: 43, charging: true } : null,
    requires_wake: false,
    playback_state: {
      kind: leader_id ? "follower" : "leader",
      leader_id,
      volume: 20,
      muted: false,
      group_volume: 20,
      now: leader_id ? null : now,
    },
    /** Not in here on a real server, but with its queue. */
    queue: "known",
  };
}

const tv = { source: "tv", transport: "playing", title: null };
const other = { source: "queue", transport: "paused", title: "Yesterday" };
const herd = { source: "queue", transport: "playing", title: "Wes Herd", ours: true };

/** Says what the players do, whenever a test changes them. A mocked response can't go on like that. */
async function stream(players: ReturnType<typeof speaker>[]) {
  const listeners = new Set<ServerResponse>();
  let up = true;
  const say = (to: ServerResponse, change: object) =>
    to.write(`data: ${JSON.stringify(change)}\n\n`);
  const server = createServer((_, response) => {
    if (!up) return void response.writeHead(502).end();
    response.writeHead(200, { "content-type": "text/event-stream" });
    say(response, { kind: "players", players });
    listeners.add(response);
    response.on("close", () => listeners.delete(response));
  });
  await new Promise<void>((done) => server.listen(0, "localhost", done));
  let last = JSON.stringify(players);
  const timer = setInterval(() => {
    const now = JSON.stringify(players);
    if (now !== last)
      for (const to of listeners) {
        say(to, { kind: "players", players });
        for (const { id } of players) say(to, { kind: "queue", player_id: id });
      }
    last = now;
  }, 50);
  const connect = (yes: boolean) => {
    up = yes;
    if (!up) server.closeAllConnections();
  };
  return {
    url: `http://localhost:${(server.address() as AddressInfo).port}/`,
    connect,
    close() {
      clearInterval(timer);
      server.closeAllConnections();
      server.close();
    },
  };
}

let streams: Awaited<ReturnType<typeof stream>>[] = [];
test.afterEach(() => {
  for (const one of streams) one.close();
  streams = [];
});

/** Returns what the players were told: which one, what to do, and the details. */
async function withPlayers(page: Page, players: ReturnType<typeof speaker>[]) {
  const told: unknown[][] = [];
  const changes = await stream(players);
  streams.push(changes);
  await page.route("**/api/v1/player/**", (route) => {
    const request = route.request();
    const [id, verb] = new URL(request.url()).pathname.split("/player/")[1]?.split("/") ?? [];
    if (id === "watch") return route.continue({ url: changes.url });
    if (request.method() === "GET") {
      const player = players.find((player) => player.id === id);
      const current = player?.playback_state?.now?.current;
      const entries = current ? [current, current] : [];
      return route.fulfill({ json: { state: player?.queue, entries } });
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
  await page.goto(`${L}/wrk_work`);
  await play(page).click();
  await page.getByRole("dialog").getByRole("button", { name: "Den" }).click();
  await expect(panel(page)).toContainText("Nothing playing");
  const library_id = L.slice(1);
  const whole = { kind: "work", work_id: "wrk_work", rec_id: "rec_solti" };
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
  const part = { ...whole, work_id: "wrk_scene" };
  expect(told.map(([, , body]) => body)).toEqual([
    { library_id, what: whole, when: "now", start_at: "rec_2" },
    { library_id, what: whole, when: "now", start_at: "wrk_scene" },
    { library_id, what: part, when: "next" },
  ]);
  // It isn't in this recording
  await page.getByRole("button", { name: "More about Szene 2" }).click();
  await expect(page.getByRole("menuitem", { name: /^Play/ })).toHaveCount(0);
  await page.keyboard.press("Escape");

  told.length = 0;
  await page.getByRole("button", { name: "Shuffle" }).click();
  await expect.poll(() => told.length).toBe(1);
  expect(told[0]![2]).toEqual({ library_id, what: whole, when: "now", shuffle: true });

  // Recordings and tags play as a whole too, and a composer only what they composed
  told.length = 0;
  for (const [place, what] of [
    ["rec_solti", { kind: "rec", rec_id: "rec_solti" }],
    ["rec_ring", { kind: "rec", rec_id: "rec_ring" }],
    ["tag_live", { kind: "tag", tag_id: "tag_live" }],
    ["tag_wagner", { kind: "tag", tag_id: "tag_wagner", attr: "composer" }],
  ] as const) {
    await page.goto(`${L}/${place}`);
    await play(page).click();
    await expect.poll(() => told.length).toBe(1);
    expect(told.pop()![2]).toMatchObject({ what });
  }
  // So does each section of a tag's page
  await page.getByRole("button", { name: "Shuffle Recordings as album artist" }).click();
  await expect.poll(() => told.length).toBe(1);
  expect(told.pop()![2]).toMatchObject({
    what: { kind: "tag", tag_id: "tag_wagner", attr: "_album_artist", on: "rec" },
    shuffle: true,
  });
});

test("music waits for the speaker from last time", async ({ page }) => {
  const told = await withPlayers(page, [speaker("den", "Den"), speaker("hall", "Hall")]);
  await page.addInitScript(() => {
    localStorage.setItem("player", "sonos_den");
    localStorage.setItem("playerName", "Den");
  });
  streams[0]!.connect(false);
  await page.goto(`${L}/rec_solti`);
  await play(page).click();
  const waiting = page.getByRole("alertdialog");
  await expect(waiting).toContainText("This plays on Den");
  await waiting.getByRole("button", { name: "Cancel" }).click();
  await expect(waiting).toBeHidden();

  await play(page).click();
  await expect(waiting).toBeVisible();
  streams[0]!.connect(true);
  await expect.poll(() => told.map(([id, verb]) => [id, verb])).toEqual([["sonos_den", "play"]]);
  await expect(waiting).toBeHidden();
  await expect(page.getByRole("dialog")).toBeHidden();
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
  await panel(page)
    .getByRole("list", { name: "Queue" })
    .getByRole("button", { name: /^(?!More)/ })
    .nth(1)
    .click();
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
  const button = panel(page).getByRole("button", { name: "Group", exact: true });
  await button.click();
  const popover = page.getByRole("dialog", { name: "Group Players" });
  await expect
    .poll(async () => {
      const [box, by] = [(await popover.boundingBox())!, (await button.boundingBox())!];
      return Math.hypot(box.x + box.width - by.x, box.y - by.y);
    })
    .toBeLessThan(1.5);
  await popover.getByRole("checkbox", { name: "Hall" }).click();
  await expect.poll(() => told).toEqual([["sonos_hall", "update", { leader_id: null }]]);
  await popover.getByRole("checkbox", { name: "Lounge" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Play along" }).click();
  await expect.poll(() => told[1]).toEqual(["sonos_tv", "update", { leader_id: "sonos_den" }]);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/player");
  await button.click();
  await expect(popover.getByRole("checkbox", { name: "Hall" })).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(popover).toBeHidden();
  await page.setViewportSize({ width: 1280, height: 720 });

  // It's there on every page, and after a refresh
  await page.goto("/library");
  await panel(page).getByRole("link", { name: "Die Walküre" }).click();
  await expect(page).toHaveURL(`${L}/wrk_work`);
  await panel(page).getByRole("button", { name: "Close the player" }).click();
  await expect(panel(page)).toBeHidden();
});

test("the panel says when a speaker keeps its queue to itself", async ({ page }) => {
  const den = speaker("den", "Den", herd);
  await withPlayers(page, [den]);
  await page.route("**/api/v1/player/sonos_den/queue", (route) =>
    route.fulfill({ json: { state: den.queue, entries: [] } })
  );
  den.queue = "unreadable";
  await page.goto(L);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByText("Den").first().click();
  await expect(panel(page)).toContainText("Den doesn’t say what’s in its queue.");
  den.queue = "reading";
  await expect(panel(page).getByLabel("Reading the queue")).toBeVisible();
  await expect(panel(page)).not.toContainText("doesn’t say");
});

test("the volume doesn't jump back while the speaker catches up", async ({ page }) => {
  const players = [speaker("den", "Den", herd)];
  const told = await withPlayers(page, players);
  await page.goto(`${L}/wrk_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page)
    .getByRole("list", { name: "Players" })
    .getByRole("button", { name: "Den" })
    .click();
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
  players[0]!.playback_state.volume = wanted;
  expect(await seen).toEqual([String(wanted)]);
  // And from then on, it follows the speaker again
  players[0]!.playback_state.volume = 5;
  await expect(slider).toHaveValue("5");
});

test("the rooms of a group and the group itself move together", async ({ page }) => {
  // The example in Sonos's documentation: from 13 to 27, it says 34 and 20, whose rounding is odd
  const players = [speaker("den", "Den", herd), speaker("hall", "Hall", undefined, "sonos_den")];
  players[0]!.playback_state.volume = 22;
  players[0]!.playback_state.group_volume = 13;
  players[1]!.playback_state.volume = 4;
  const told = await withPlayers(page, players);
  await page.goto(`${L}/wrk_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page)
    .getByRole("list", { name: "Players" })
    .getByRole("button", { name: "Den" })
    .click();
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
  players[1]!.playback_state.volume = 60;
  await expect(hall!).toHaveValue("60", { timeout: 6000 });
  expect(await places).toBeGreaterThan(4);
});

test("the bar without a handle can be dragged to another place in the track", async ({ page }) => {
  const told = await withPlayers(page, [speaker("den", "Den", { ...herd, transport: "paused" })]);
  await page.goto(`${L}/wrk_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByRole("list", { name: "Players" }).getByRole("button").nth(1).click();
  const slider = panel(page).getByRole("slider", { name: "Position" });
  await expect(slider).toHaveValue("60000");
  const bar = (await panel(page).locator("[data-slot=slider]").first().boundingBox())!;
  const y = bar.y + bar.height / 2;
  await page.mouse.move(bar.x + bar.width / 4, y);
  await page.mouse.down();
  await page.mouse.move(bar.x + bar.width / 2, y, { steps: 5 });
  expect(told).toEqual([]);
  await page.mouse.up();
  await expect.poll(() => told.length).toBe(1);
  const { kind, position_ms } = told[0]![2] as { kind: string; position_ms: number };
  expect(kind).toBe("seek");
  expect(Math.abs(position_ms - 121_000)).toBeLessThan(2000);
});

test("the leader of a group can leave it, and the panel follows the music", async ({ page }) => {
  const players = [
    speaker("den", "Den", herd),
    speaker("hall", "Hall", undefined, "sonos_den"),
    speaker("porch", "Porch", undefined, "sonos_den"),
  ];
  const told = await withPlayers(page, players);
  await page.goto(`${L}/wrk_work`);
  await page.getByRole("button", { name: "Player" }).click();
  const list = panel(page).getByRole("list", { name: "Players" }).getByRole("button");
  await list.nth(1).click();

  // Choosing the same one again only closes the list
  await panel(page).getByRole("button", { name: "Den + Hall + Porch" }).click();
  await expect(list.nth(1)).toHaveAttribute("aria-current", "true");
  await list.nth(1).click();
  await expect(list).toBeHidden();
  await expect(panel(page).getByTestId("current")).toContainText("Wes Herd");

  await panel(page).getByRole("button", { name: "Group", exact: true }).click();
  const box = (name: string) =>
    page.getByRole("dialog", { name: "Group Players" }).getByRole("checkbox", { name });
  await box("Den").click();
  await expect.poll(() => told).toEqual([["sonos_den", "update", { leader_id: null }]]);
  // It takes speakers a moment
  await expect(box("Den")).toHaveAttribute("aria-busy", "true");
  await expect(box("Hall")).toHaveAttribute("aria-busy", "false");
  players[0] = speaker("den", "Den");
  players[1] = speaker("hall", "Hall", herd);
  players[2] = speaker("porch", "Porch", undefined, "sonos_hall");
  await expect(panel(page).getByRole("button", { name: "Hall + Porch" })).toBeVisible();
  await expect(panel(page).getByTestId("current")).toContainText("Wes Herd");
  await expect(box("Den")).not.toBeChecked();
  await expect(box("Den")).toHaveAttribute("aria-busy", "false");
  await expect(box("Hall")).toBeChecked();

  await expect(box("Porch")).toContainText("43%");
  await expect(box("Porch").getByLabel("Battery, charging")).toBeVisible();
  await expect(box("Den")).not.toContainText("%");

  // The last one can't leave itself
  players[2] = speaker("porch", "Porch");
  await expect(box("Porch")).not.toBeChecked();
  await expect(box("Hall")).toBeDisabled();
});

test("a menu leads to what's playing, if it's from a library", async ({ page }) => {
  const players = [speaker("den", "Den", herd)];
  await withPlayers(page, players);
  const person = (id: string, name: string) => ({ id: `tag_${id}`, kind: "person", name });
  let artists = [person("solti", "Georg Solti"), person("live", "Birgit Nilsson")];
  await page.route(`**${L}/rec/rec_1/related`, (route) =>
    route.fulfill({
      json: {
        works: [{ id: "wrk_work", name: "Die Walküre", rec_id: "rec_solti" }],
        recs: [],
        composers: [person("wagner", "Richard Wagner")],
        artists,
      },
    })
  );
  await page.goto(`${L}/work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByRole("list", { name: "Players" }).getByRole("button").nth(1).click();
  const more = panel(page).getByRole("button", { name: "More about what’s playing" });
  const go = (to: string) => page.getByRole("menuitem", { name: `Go to ${to}` });
  for (const [to, url] of [
    ["Work", /wrk_work/],
    ["Recording", /rec_1$/],
    ["Composer", /tag_wagner/],
  ] as const) {
    await more.click();
    await go(to).click();
    await expect(page).toHaveURL(url);
  }
  await more.click();
  await go("Artist").click();
  await page.getByRole("menuitem", { name: "Birgit Nilsson" }).click();
  await expect(page).toHaveURL(/tag_live/);

  artists = [];
  await page.reload();
  await more.click();
  await expect(go("Composer")).toBeEnabled();
  await expect(go("Artist")).toBeDisabled();
  await page.keyboard.press("Escape");

  players[0] = speaker("den", "Den", other);
  await expect(panel(page).getByTestId("current")).toContainText("Yesterday");
  await expect(more).toBeHidden();
});

test("the panel can be made wider, and long names fit in it", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 1024 });
  const long = "Donaudampfschifffahrtsgesellschaft".repeat(4);
  await withPlayers(page, [
    speaker("den", long, { ...herd, title: long }),
    speaker("hall", `${long} 2`),
  ]);
  await page.goto(`${L}/wrk_work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page).getByRole("list", { name: "Players" }).getByRole("button").nth(1).click();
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

  const handle = (await page.locator("[data-slot=resizable-handle]").boundingBox())!;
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
  await expect(panel(page).getByRole("list", { name: "Players" }).getByRole("button")).toHaveCount(
    3
  );
  expect(await fits()).toBe(true);
});

test("a phone has a small player that opens", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 667 });
  const told = await withPlayers(page, [speaker("den", "Den", herd)]);
  await page.goto(`${L}/work`);
  await page.getByRole("link", { name: "Open the player" }).click();
  await panel(page)
    .getByRole("list", { name: "Players" })
    .getByRole("button", { name: "Den" })
    .click();
  await panel(page).getByRole("link", { name: "Solti, 1965" }).click();
  await expect(page).toHaveURL(`${L}/rec_solti`);
  await expect(panel(page)).toBeHidden();
  const small = page.getByRole("link", { name: "Open the player" });
  await expect(small).toHaveText("Wes HerdDen");
  // A quarter of the track has played
  const played = (await page.getByTestId("played").boundingBox())!;
  expect(played.width / 375).toBeCloseTo(0.25, 1);

  // While it connects, it's as tall, so the page stays where it is
  const height = async () => (await small.boundingBox())!.height;
  const tall = await height();
  streams[0]!.connect(false);
  await expect(small).toHaveText("Connecting…");
  expect(await height()).toBe(tall);
  await page.reload();
  await expect(small).toHaveText("Connecting…");
  expect(await height()).toBe(tall);
  streams[0]!.connect(true);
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

test("the player waits for the server, and for a speaker that's away", async ({ page }) => {
  const den = speaker("den", "Den", herd);
  const players = [den, speaker("hall", "Hall")];
  await withPlayers(page, players);
  await page.goto(`${L}/work`);
  await page.getByRole("button", { name: "Player" }).click();
  await panel(page)
    .getByRole("list", { name: "Players" })
    .getByRole("button", { name: "Den" })
    .click();
  const pause = panel(page).getByRole("button", { name: "Pause" });
  await expect(pause).toBeEnabled();

  streams[0]!.connect(false);
  await expect(panel(page).getByRole("status")).toHaveText("Connecting…");
  await expect(panel(page).locator("[inert]")).toContainText("Wes Herd");
  streams[0]!.connect(true);
  await expect(panel(page).getByRole("status")).toBeHidden();
  await expect(pause).toBeEnabled();

  players.shift();
  await expect(panel(page)).toContainText("Den isn’t on the network.");
  await page.reload();
  await expect(panel(page)).toContainText("Den isn’t on the network.");
  players.unshift(den);
  await expect(panel(page).getByTestId("current")).toContainText("Wes Herd");
});

test("a speaker that's asleep is last, and a tap wakes it", async ({ page }) => {
  const porch = speaker("porch", "Porch");
  const awake = { requires_wake: false, playback_state: porch.playback_state };
  const asleep = { requires_wake: true, playback_state: null };
  Object.assign(porch, asleep);
  const told = await withPlayers(page, [porch, speaker("den", "Den", herd)]);
  let woken = 0;
  let answer = (_status: number) => {};
  await page.route("**/api/v1/player/sonos_porch/wake", async (route) => {
    woken++;
    const status = await new Promise<number>((done) => (answer = done));
    await route.fulfill(status === 204 ? { status } : { status, json: { error: "Gone" } });
  });
  await page.goto(L);
  await page.getByRole("button", { name: "Player" }).click();
  const list = panel(page).getByRole("list", { name: "Players" }).getByRole("button");
  await expect(list.nth(1)).toContainText("Den");
  await expect(list.nth(2)).toContainText("Porch");
  await expect(list.nth(2)).toContainText("Asleep");
  // Who knows what's left by now
  await expect(list.nth(2)).not.toContainText("43%");

  // Impatience does nothing
  await list.nth(2).click();
  await expect(list.nth(2)).toContainText("Waking up…");
  await list.nth(2).click();
  answer(502);
  await expect(list.nth(2)).toContainText("Didn’t wake up");
  expect(woken).toBe(1);
  await list.nth(2).click();
  await expect(list.nth(2)).toContainText("Waking up…");
  Object.assign(porch, awake);
  await expect(list.nth(1)).toContainText("Porch");
  await expect(list.nth(1)).toContainText("43%");
  answer(204);
  expect(woken).toBe(2);
  // Waking it didn't choose it
  await list.nth(1).click();
  await expect(panel(page)).toContainText("Nothing playing");
  await expect(list).toHaveCount(0);

  // The chosen one falls asleep, and is there again when it wakes up
  Object.assign(porch, asleep);
  await expect(panel(page)).toContainText("Porch is asleep.");
  Object.assign(porch, awake);
  await expect(list).toHaveCount(0);
  await expect(panel(page)).toContainText("Porch");
  expect(told).toEqual([]);
});

test("an admin sees how the server follows the speakers", async ({ page }) => {
  const den = speaker("den", "Den", herd);
  const kind = {
    protocol_id: "sonos",
    name: "Sonos",
    enabled: true,
    state: "waiting",
    since: "2026-12-25T10:00:00Z",
    error: "The player doesn't answer",
    next_try_at: "2026-12-25T10:01:00Z" as string | null,
    players: [
      den,
      speaker("hall", "Hall", undefined, "sonos_den"),
      { ...speaker("porch", "Porch"), requires_wake: true, playback_state: null },
    ].map((player) => ({
      ...player,
      serial: "00-00-00-00-00-00:0",
      ip: "192.0.2.1",
      pages: [
        { name: "Diagnostics", pages: [{ name: "Status", url: "http://192.0.2.1:1400/status" }] },
      ],
    })),
  };
  let restarts = 0;
  await withPlayers(page, [den]);
  await page.route("**/api/v1/admin/media_player**", (route) => route.fulfill({ json: [kind] }));
  await page.route("**/api/v1/admin/media_player/restart", (route) => {
    restarts++;
    Object.assign(kind, { state: "running", error: null, next_try_at: null });
    return route.fulfill({ status: 204 });
  });
  await page.route("**/api/v1/admin/media_player/sonos", (route) => {
    Object.assign(kind, route.request().postDataJSON());
    return route.fulfill({ status: 204 });
  });
  await page.goto("/settings");
  await page.getByRole("link", { name: "Media Players" }).click();
  const main = page.getByRole("main");
  await expect(main).toContainText("Failed since");
  await expect(main).toContainText("The player doesn't answer");
  await expect(main.getByRole("row", { name: "Den" }).first()).toContainText(
    "Playing Wes Herd1:00"
  );
  await expect(main.getByRole("row", { name: "Hall" })).toContainText("Grouped to Den");
  await expect(main.getByRole("row", { name: "Porch" })).toContainText("Asleep");
  await expect(main.getByRole("row", { name: "Den" }).first()).toContainText("192.0.2.1");
  await main.getByRole("button", { name: "Pages of Den" }).click();
  const status = page.getByRole("menuitem", { name: "Status" });
  await expect(status).toHaveAttribute("href", "http://192.0.2.1:1400/status");
  await expect(status).toHaveAttribute("target", "_blank");
  await page.keyboard.press("Escape");
  await main.getByRole("button", { name: "Restart All" }).click();
  await expect(main).toContainText("Running since");
  expect(restarts).toBe(1);

  const toggle = main.getByRole("switch", { name: "Sonos" });
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect(main).toContainText("Disabled");
  await expect(main).not.toContainText("Running since");
  expect(kind.enabled).toBe(false);
  await toggle.click();
  await expect(toggle).toBeChecked();
  await expect(main).toContainText("Running since");

  // This is the real setting
  const host = main.getByLabel("Speaker address");
  await host.fill("kitchen");
  await main.getByRole("button", { name: "Save" }).click();
  await expect(main.getByRole("alert")).toContainText("IP address");
  await host.fill("192.0.2.7");
  await main.getByRole("button", { name: "Save" }).click();
  await expect(main.getByRole("alert")).toBeHidden();
  await page.reload();
  await expect(host).toHaveValue("192.0.2.7");
  await host.fill("");
  const saved = page.waitForResponse((response) => response.request().method() === "DELETE");
  await main.getByRole("button", { name: "Save" }).click();
  await saved;
  await page.reload();
  await expect(host).toHaveValue("");
});

/** Answers for the music, and says which files were asked for, without what's after the `?`. */
async function withFiles(page: Page) {
  const tone = readFileSync(new URL("tone.ogg", import.meta.url)); // 3 seconds
  const asked: string[] = [];
  await page.route("**/api/v1/media/**", (route) => {
    const { pathname } = new URL(route.request().url());
    asked.push(pathname.split("/media/")[1]!);
    const [, from = "0", to] =
      /bytes=(\d+)-(\d*)/.exec(route.request().headers().range ?? "") ?? [];
    const end = to ? Math.min(Number(to), tone.length - 1) : tone.length - 1;
    return route.fulfill({
      status: 206,
      contentType: "audio/ogg",
      headers: {
        "accept-ranges": "bytes",
        "content-range": `bytes ${from}-${end}/${tone.length}`,
      },
      body: tone.subarray(Number(from), end + 1),
    });
  });
  const track = (n: number) => {
    const { track, ...rest } = entry({ ...herd, title: `Track ${n}` });
    return { ...rest, duration_ms: 3000, track: { ...track, id: `rec_${n}` } };
  };
  const wanted: unknown[] = [];
  await page.route("**/api/v1/tracks_to_play", (route) => {
    const body = route.request().postDataJSON();
    wanted.push(body);
    const entries = body.when === "last" ? [track(4)] : [track(1), track(2), track(3)];
    return route.fulfill({ json: { entries, start_at: 0 } });
  });
  return { asked, wanted };
}

test("music plays on this device, one track after another", async ({ page }) => {
  const told = await withPlayers(page, [speaker("den", "Den")]);
  const { asked, wanted } = await withFiles(page);
  await page.goto(`${L}/rec_solti`);
  await play(page).click();
  const choices = page.getByRole("dialog").getByRole("list").getByRole("button");
  await expect(choices).toHaveText([/^This Device/, /^Den/]);
  await choices.first().click();
  const current = panel(page).getByTestId("current");
  const pause = panel(page).getByRole("button", { name: "Pause" });
  await expect(current).toContainText("Track 1");
  await expect(pause).toBeEnabled();
  // The next one is ready before this one ends
  const file = (n: number) => `${L.slice(1)}/rec_${n}/transcode.ogg`;
  await expect.poll(() => asked).toContain(file(2));
  await expect(current).toContainText("Track 1");
  await expect(current).toContainText("Track 2");
  await pause.click();
  await expect(panel(page).getByRole("button", { name: "Play", exact: true })).toBeVisible();

  await page.getByRole("button", { name: "More about playing this" }).click();
  await page.getByRole("menuitem", { name: "Play last" }).click();
  const queue = panel(page)
    .getByRole("list", { name: "Queue" })
    .getByRole("button", { name: /^(?!More)/ });
  await expect(queue).toHaveCount(4);
  expect(wanted).toHaveLength(2);
  await expect(panel(page).getByRole("button", { name: "Group", exact: true })).toBeHidden();
  const volume = panel(page).getByRole("slider", { name: "Volume" });
  await volume.press("ArrowLeft");
  await expect(volume).toHaveValue("99");
  await expect.poll(() => page.evaluate(() => localStorage.getItem("volume"))).toBe("99");

  // A refresh keeps the queue, but can't play on by itself
  await panel(page).getByRole("slider", { name: "Position" }).press("End");
  await page.reload();
  await expect(current).toContainText("Track 2");
  await expect(volume).toHaveValue("99");
  await expect(queue).toHaveCount(4);
  await queue.nth(3).click();
  await expect(current).toContainText("Track 4");
  // After the last one, it's back at the beginning
  await expect(current).toContainText("Track 1");
  await expect(panel(page).getByRole("button", { name: "Play", exact: true })).toBeEnabled();
  expect(told).toEqual([]);

  // The server is away, but this goes on
  streams[0]!.connect(false);
  await panel(page).getByRole("button", { name: "This Device", exact: true }).click();
  await expect(panel(page).getByRole("button", { name: /^Den/ })).toBeDisabled();
  await panel(page).getByRole("list", { name: "Players" }).getByRole("button").first().click();
  await panel(page).getByRole("button", { name: "Play", exact: true }).click();
  await expect(pause).toBeEnabled();
});

test("this device says why it can't play something", async ({ page }) => {
  await withPlayers(page, []);
  await withFiles(page);
  await page.route("**/api/v1/media/**", (route) =>
    route.fulfill({ status: 500, json: { error: "The file is gone" } })
  );
  await page.addInitScript(() => localStorage.setItem("player", "browser_this"));
  await page.goto(`${L}/rec_solti`);
  await play(page).click();
  await expect(panel(page).getByRole("alert")).toContainText("couldn't play");
  await expect(panel(page).getByRole("button", { name: "Play", exact: true })).toBeEnabled();
});

test("a queue saved by an older version of the app is forgotten", async ({ page }) => {
  await withPlayers(page, []);
  await page.addInitScript(() => {
    localStorage.setItem("player", "browser_this");
    localStorage.setItem("playerOpen", "1");
    const track = { id: "trk_1", name: "Old", comps: [] };
    sessionStorage.setItem("queue", JSON.stringify([{ name: "Old", track }]));
    sessionStorage.setItem("queueAt", '{"index":0,"from":0}');
  });
  await page.goto(`${L}/rec_solti`);
  await expect(play(page)).toBeVisible();
  await expect(page.getByText("Something went wrong")).toBeHidden();
});

test("whoever may not use the speakers can still listen on this device", async ({ page }) => {
  await withPlayers(page, [speaker("den", "Den")]);
  await withFiles(page);
  const permission = { admin: false, write: false, play: false, read: true };
  const me = { id: "usr_1", name: "Ada", email: "ada@example.com", kind: "user", permission };
  await page.route("**/api/v1/me", (route) => route.fulfill({ json: me }));
  await page.goto(`${L}/rec_solti`);
  await play(page).click();
  await expect(panel(page).getByTestId("current")).toContainText("Track 1");
  await panel(page).getByRole("button", { name: "This Device", exact: true }).click();
  const list = panel(page).getByRole("list", { name: "Players" });
  await expect(list.getByRole("button")).toHaveCount(1);
  await expect(panel(page)).not.toContainText("No other players");
});

test("the queue fades where there's more of it", async ({ page }) => {
  await withPlayers(page, [speaker("den", "Den", herd)]);
  let count = 40;
  const long = (n: number) => ({ ...entry(herd), title: `Track ${n + 1}`, track: null });
  await page.route("**/api/v1/player/*/queue", (route) =>
    route.fulfill({
      json: { state: "known", entries: Array.from({ length: count }, (_, n) => long(n)) },
    })
  );
  await page.addInitScript(() => {
    localStorage.setItem("player", "sonos_den");
    localStorage.setItem("playerOpen", "1");
  });
  await page.goto(`${L}/rec_solti`);
  const box = panel(page).locator("[data-fade]");
  const scroll = (top: number) => box.evaluate((it, to) => void (it.scrollTop = to), top);
  await expect(box).toHaveAttribute("data-fade", "bottom");
  await scroll(200);
  await expect(box).toHaveAttribute("data-fade", "top bottom");
  await scroll(99_999);
  await expect(box).toHaveAttribute("data-fade", "top");
  count = 2;
  await page.reload();
  await expect(panel(page).getByRole("list", { name: "Queue" })).toBeVisible();
  await expect(box).toHaveAttribute("data-fade", "");
});
