import { expect, test } from "@playwright/test";
import { ada } from "./user";

test("a new server asks for its first user", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveURL("/setup");
  await page.getByLabel("Name").fill(ada.name);
  await page.getByLabel("Email").fill(ada.email);

  await page.getByLabel("Password").fill("short");
  await page.getByRole("button", { name: "Create user" }).click();
  await expect(page.getByRole("alert")).toBeVisible();

  await page.getByLabel("Password").fill(ada.password);
  await page.getByRole("button", { name: "Create user" }).click();
  await expect(page).toHaveURL("/library");
  await page.getByRole("link", { name: "Profile" }).click();
  await expect(page.getByLabel("Name")).toHaveValue(ada.name);

  // Only once
  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page).toHaveURL("/login");
  await page.goto("/setup");
  await expect(page).toHaveURL("/login");
});
