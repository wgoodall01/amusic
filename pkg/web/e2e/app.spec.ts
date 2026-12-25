import { expect, test } from "@playwright/test";
import { ada, logIn } from "./user";

test("the web app shows what the API says", async ({ page, baseURL }) => {
  const origins = new Set<string>();
  const problems: string[] = [];
  page.on("request", (r) => origins.add(new URL(r.url()).origin));
  page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
  page.on("pageerror", (e) => problems.push(e.message));

  await logIn(page);
  await expect(page.getByTestId("version")).toHaveText(/^\d+\.\d+\.\d+$/);
  await expect(page.getByTestId("app-dir")).toHaveText("healthy");
  await expect(page.getByTestId("media-dir")).toHaveText("healthy");

  const again = page.waitForResponse("**/api/v1/health");
  await page.getByRole("button", { name: "Check again" }).click();
  expect((await again).status()).toBe(200);

  expect([...origins]).toEqual([new URL(baseURL!).origin]);
  expect(problems).toEqual([]);
});

test("the web app lists libraries, even one with a problem", async ({ page, request }) => {
  const session = await request.post("/api/auth/session", {
    data: { email: ada.email, password: ada.password },
  });
  const headers = { Authorization: `Bearer ${(await session.json()).token}` };
  const data = { name: "Opera & Lieder" };
  const created = await request.post("/api/v1/libraries", { headers, data });
  expect(created.status()).toBe(200);
  await logIn(page);
  await expect(page.getByTestId("libraries")).toContainText("Opera & Lieder");

  await page.route("**/api/v1/libraries/search?*", (route) =>
    route.fulfill({
      json: { records: [{ id: "lib_x", library: null, problem: "newer" }], next_cursor: null },
    })
  );
  await page.reload();
  await expect(page.getByTestId("libraries")).toHaveText(/lib_x.*newer version/);
});

test("the web app says which folder is unhealthy", async ({ page }) => {
  await page.route("**/api/v1/health", (route) =>
    route.fulfill({
      status: 503,
      json: { status: "unhealthy", app_dir: "healthy", media_dir: "unhealthy" },
    })
  );
  await logIn(page);
  await expect(page.getByTestId("app-dir")).toHaveText("healthy");
  await expect(page.getByTestId("media-dir")).toHaveText("unhealthy");
});

test("an address that isn't a file opens the web app", async ({ page }) => {
  await page.goto("/no/such/page");
  await expect(page.getByText("There is no such page.")).toBeVisible();
});

test("an unknown API address is a JSON 404, not the web app", async ({ request }) => {
  for (const path of ["/api", "/api/nope", "/api/v1/nope"]) {
    const response = await request.get(path);
    expect(response.status(), path).toBe(404);
    expect(response.headers()["content-type"], path).toBe("application/json");
  }
});

test("the API documents itself", async ({ page }) => {
  await page.goto("/api/docs/");
  await expect(page.getByText("/api/v1/version")).toBeVisible();
});
