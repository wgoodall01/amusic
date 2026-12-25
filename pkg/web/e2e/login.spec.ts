import { expect, test } from "@playwright/test";
import { ada, logIn } from "./user";

test("pages need a login", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveURL("/login");

  await logIn(page, "wrong");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page).toHaveURL("/login");

  await logIn(page);
  await expect(page).toHaveURL("/");
  await expect(page.getByTestId("me")).toHaveText(ada.name);
  await page.reload();
  await expect(page.getByTestId("me")).toHaveText(ada.name);
});

test("logging out ends the session, in every tab", async ({ page, context, request }) => {
  await logIn(page);
  await expect(page.getByTestId("me")).toHaveText(ada.name);
  const token = await page.evaluate(() => localStorage.getItem("token"));
  const other = await context.newPage();
  await other.goto("/");
  await expect(other.getByTestId("me")).toHaveText(ada.name);

  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page).toHaveURL("/login");
  await expect(other).toHaveURL("/login");
  const headers = { authorization: `Bearer ${token}` };
  expect((await request.get("/api/v1/me", { headers })).status()).toBe(401);
});

test("a session that ended elsewhere goes back to the login", async ({ page }) => {
  await logIn(page);
  await expect(page.getByTestId("me")).toHaveText(ada.name);
  await page.evaluate(async () => {
    const headers = { authorization: `Bearer ${localStorage.getItem("token")}` };
    await fetch("/api/auth/session", { method: "DELETE", headers });
  });
  await page.reload();
  await expect(page).toHaveURL("/login");
});
