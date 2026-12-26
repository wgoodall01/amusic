import { expect, test } from "@playwright/test";
import { choose, logIn } from "./user";

test("the web app shows what the API says", async ({ page, baseURL }) => {
  const origins = new Set<string>();
  const problems: string[] = [];
  page.on("request", (r) => origins.add(new URL(r.url()).origin));
  page.on(
    "console",
    (m) => m.type() === "error" && problems.push(`${m.text()} ${m.location().url}`)
  );
  page.on("pageerror", (e) => problems.push(e.message));

  await logIn(page);
  await choose(page, "Server Settings");
  await page.getByRole("link", { name: "Server", exact: true }).click();
  await expect(page.getByTestId("version")).toHaveText(/^\d+\.\d+\.\d+$/);
  await expect(page.getByTestId("app-dir")).toHaveText("healthy");
  await expect(page.getByTestId("media-root")).toHaveText("healthy");
  for (const name of ["ffmpeg", "ffprobe"])
    await expect(page.getByTestId(name)).toContainText(/^n?\d+\..*\/ff/);
  await page.getByText("Build details").click();
  await expect(page.getByText(/configuration:.*--enable-libopus/).first()).toBeVisible();

  const again = page.waitForResponse("**/api/v1/health");
  await page.getByRole("button", { name: "Check again" }).click();
  expect((await again).status()).toBe(200);

  expect([...origins]).toEqual([new URL(baseURL!).origin]);
  expect(problems).toEqual([]);
});

test("the web app says which folder is unhealthy", async ({ page }) => {
  await page.route("**/api/v1/health", (route) =>
    route.fulfill({
      status: 503,
      json: { status: "unhealthy", app_dir: "healthy", media_root: "unhealthy" },
    })
  );
  await logIn(page);
  await choose(page, "Server Settings");
  await page.getByRole("link", { name: "Server", exact: true }).click();
  await expect(page.getByTestId("app-dir")).toHaveText("healthy");
  await expect(page.getByTestId("media-root")).toHaveText("unhealthy");
});

test("an address that isn't a file opens the web app", async ({ page }) => {
  await page.goto("/no/such/page");
  await expect(page.getByText("There is no such page.")).toBeVisible();
});

test("a Home Screen gets the app's name and icon", async ({ page, request }) => {
  await page.goto("/login");
  const link = (rel: string) => page.locator(`link[rel="${rel}"]`).getAttribute("href");
  await expect(page.locator('meta[name="apple-mobile-web-app-title"]')).toHaveAttribute(
    "content",
    "amusic"
  );
  const manifest = await (await request.get((await link("manifest"))!)).json();
  expect(manifest).toMatchObject({ name: "amusic", display: "standalone" });
  const pngs = manifest.icons.map(({ src }: { src: string }) => src);
  for (const png of [await link("apple-touch-icon"), ...pngs])
    expect((await request.get(png)).headers()["content-type"], png).toBe("image/png");
  const svg = await request.get((await link("icon"))!);
  expect(svg.headers()["content-type"]).toBe("image/svg+xml");
});

test("the page can't be zoomed by pinching", async ({ browser }) => {
  const context = await browser.newContext({ isMobile: true, hasTouch: true });
  const page = await context.newPage();
  await page.goto("/login");
  await expect(page.getByRole("button", { name: "Log in" })).toBeVisible();
  const cdp = await context.newCDPSession(page);
  await cdp.send("Input.synthesizePinchGesture", { x: 200, y: 200, scaleFactor: 2 });
  expect(await page.evaluate(() => visualViewport!.scale)).toBe(1);
  // Only Safari has this event
  const stopped = await page.evaluate(
    () =>
      !document.body.dispatchEvent(new Event("gesturestart", { cancelable: true, bubbles: true }))
  );
  expect(stopped).toBe(true);
  await context.close();
});

test("an unknown API address is a JSON 404, not the web app", async ({ request }) => {
  for (const path of ["/api", "/api/nope", "/api/v1/nope"]) {
    const response = await request.get(path);
    expect(response.status(), path).toBe(404);
    expect(response.headers()["content-type"], path).toBe("application/json");
  }
});

test("the API documents itself, without other sites", async ({ page, baseURL }) => {
  const origins = new Set<string>();
  page.on("request", (r) => r.url().startsWith("http") && origins.add(new URL(r.url()).origin));
  await page.goto("/api/docs/");
  await expect(page.getByText("/api/v1/version")).toBeVisible();
  expect([...origins]).toEqual([new URL(baseURL!).origin]);
});
