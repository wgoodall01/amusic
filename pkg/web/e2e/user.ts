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
