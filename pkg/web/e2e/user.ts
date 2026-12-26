import type { Page } from "@playwright/test";

/** Whom setup.spec.ts creates. */
export const ada = { name: "Ada", email: "ada@example.com", password: "correct horse" };

export async function logIn(page: Page, password = ada.password, email = ada.email) {
  await page.goto("/login");
  await fillIn(page, password, email);
}

/** Logs in on whatever login page we're on. */
export async function fillIn(page: Page, password = ada.password, email = ada.email) {
  await page.getByLabel("Email").fill(email);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Log in" }).click();
}

/** What the logo opens. */
export async function openMenu(page: Page) {
  await page.getByRole("button", { name: "Menu", exact: true }).click();
  return page.getByRole("dialog", { name: "Menu" });
}

export async function choose(page: Page, item: "Profile" | "Server Settings") {
  await (await openMenu(page)).getByRole("link", { name: item }).click();
}

export async function logOut(page: Page) {
  await choose(page, "Profile");
  await page.getByRole("button", { name: "Log out", exact: true }).click();
}
