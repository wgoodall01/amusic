import { expect, test } from "@playwright/test";
import { ada, fillIn, logIn } from "./user";

test("pages need a login", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveURL("/login");

  await logIn(page, "wrong");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page).toHaveURL("/login");

  await logIn(page);
  await expect(page).toHaveURL("/library");
  await page.goto("/profile");
  await expect(page.getByLabel("Name")).toHaveValue(ada.name);
});

test("logging in returns to the page that needed it", async ({ page }) => {
  await page.goto("/settings/server?a=1#b");
  await expect(page).toHaveURL("/login?returnTo=%2Fsettings%2Fserver%3Fa%3D1%23b");
  await fillIn(page);
  await expect(page).toHaveURL("/settings/server?a=1#b");
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
});

test("logging in never leads to another site", async ({ page, baseURL }) => {
  const elsewhere = [
    "https://example.com/",
    "//example.com/",
    "/\\example.com/",
    "/\t/example.com/",
    "/.//example.com/",
    "/x/..//example.com/",
    "javascript:alert(1)",
    "example.com",
    "/login?returnTo=//example.com",
  ];
  const origins = new Set<string>();
  page.on("request", (r) => r.isNavigationRequest() && origins.add(new URL(r.url()).origin));
  await logIn(page); // From here on, the login page only passes us on
  await expect(page).toHaveURL("/library");
  for (const returnTo of elsewhere) {
    await page.goto(`/login?${new URLSearchParams({ returnTo })}`);
    await expect(page.getByRole("heading", { name: "Libraries" }), returnTo).toBeVisible();
    await expect(page, returnTo).toHaveURL("/library");
  }
  expect([...origins]).toEqual([new URL(baseURL!).origin]);
});

test("logging out ends the session, in every tab", async ({ page, context, request }) => {
  await logIn(page);
  await page.getByRole("link", { name: "Profile" }).click();
  await expect(page.getByLabel("Name")).toHaveValue(ada.name);
  const token = await page.evaluate(() => localStorage.getItem("token"));
  const other = await context.newPage();
  await other.goto("/");
  await expect(other.getByRole("heading", { name: "Libraries" })).toBeVisible();

  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page).toHaveURL("/login");
  await expect(other).toHaveURL("/login");
  const headers = { authorization: `Bearer ${token}` };
  expect((await request.get("/api/v1/me", { headers })).status()).toBe(401);
});

test("a session that ended elsewhere goes back to the login", async ({ page }) => {
  await logIn(page);
  await expect(page.getByRole("heading", { name: "Libraries" })).toBeVisible();
  await page.evaluate(async () => {
    const headers = { authorization: `Bearer ${localStorage.getItem("token")}` };
    await fetch("/api/auth/session", { method: "DELETE", headers });
  });
  await page.reload();
  await expect(page).toHaveURL("/login");
});
