import { expect, test, type Page } from "@playwright/test";
import { ada, choose, openMenu } from "./user";

// It's for everyone on the server, so these run after all the others, one by one
test.describe.configure({ mode: "serial" });

const SETTING = "/api/v1/admin/config/auth.login_screen";
const bob = { name: "Bob", email: "bob.home@example.com", password: "battery staple" };
let headers: { authorization: string };

test.beforeAll(async ({ request }) => {
  const { email, password } = ada;
  const session = await request.post("/api/auth/session", { data: { email, password } });
  headers = { authorization: `Bearer ${(await session.json()).token}` };
  const permission = { admin: false, read: true, write: false, play: false };
  const user = await request.post("/api/v1/admin/user", { headers, data: { ...bob, permission } });
  expect(user.ok()).toBe(true);
  expect((await request.put(SETTING, { headers, data: { value: "home" } })).ok()).toBe(true);
});

test.afterAll(async ({ request }) => {
  await request.delete(SETTING, { headers });
});

const profile = (page: Page, name: string) =>
  page.getByTestId("profiles").getByRole("button", { name, exact: true });

async function signOut(page: Page) {
  await (await openMenu(page)).getByRole("button", { name: "Sign Out" }).click();
  await expect(page).toHaveURL(/^[^?]*\/login/);
}

test("the first time, someone chooses a PIN", async ({ page }) => {
  await page.goto("/profile");
  await expect(profile(page, "Bob")).toBeVisible();
  await profile(page, ada.name).click();
  await page.getByLabel("Password").fill("wrong");
  await page.getByLabel("New PIN, 4 to 12 digits").fill("01234");
  await page.getByLabel("Confirm new PIN").fill("01235");
  await page.getByRole("button", { name: "Log in", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("aren’t the same");
  await page.getByLabel("Confirm new PIN").fill("01234");
  await page.getByRole("button", { name: "Log in", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("password is wrong");

  // An admin can't go without
  await page.getByLabel("Password").fill(ada.password);
  await page.getByRole("checkbox", { name: "No PIN" }).click();
  await page.getByRole("button", { name: "Log in", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("has to have a PIN");
  await page.getByRole("checkbox", { name: "No PIN" }).click();
  await page.getByLabel("New PIN, 4 to 12 digits").fill("01234");
  await page.getByLabel("Confirm new PIN").fill("01234");
  await page.getByRole("button", { name: "Log in", exact: true }).click();
  await expect(page).toHaveURL("/profile");
  await expect(page.getByLabel("Name")).toHaveValue(ada.name);
  await expect(page.getByRole("checkbox", { name: "No PIN" })).toHaveCount(0);

  // From then on, only the PIN
  await signOut(page);
  await profile(page, ada.name).click();
  await expect(page.getByTestId("dots").locator("span")).toHaveCount(5);
  await page.keyboard.type("99999");
  await expect(page.getByRole("alert")).toContainText("PIN is wrong");
  await expect(page.getByTestId("dots").locator("[data-filled]")).toHaveCount(0);
  await page.keyboard.type("01234");
  await expect(page).toHaveURL("/library");
});

test("without a PIN, a click is enough", async ({ page }) => {
  await page.goto("/login");
  await profile(page, "Bob").click();
  await page.getByLabel("Password").fill(bob.password);
  await page.getByRole("checkbox", { name: "No PIN" }).click();
  await page.getByRole("button", { name: "Log in", exact: true }).click();
  await expect(page).toHaveURL("/library");
  await signOut(page);
  await profile(page, "Bob").click();
  await expect(page).toHaveURL("/library");

  await choose(page, "Profile");
  await page.getByLabel("Current password, to change your PIN").fill(bob.password);
  await page.getByLabel("New PIN, 4 to 12 digits").fill("4321");
  await page.getByLabel("Confirm new PIN").fill("4321");
  await page.getByRole("button", { name: "Change PIN" }).click();
  await expect(page.getByRole("status")).toHaveText("Your PIN has changed.");
  await signOut(page);
  await profile(page, "Bob").click();
  await page.getByLabel("PIN for Bob").fill("4321");
  await expect(page).toHaveURL("/library");
});

test("an admin sets PINs, and chooses the login screen", async ({ page }) => {
  await page.goto("/settings/user");
  await page.getByRole("button", { name: "Log in with email" }).click();
  await page.getByLabel("Email").fill(ada.email);
  await page.getByLabel("Password").fill(ada.password);
  await page.getByRole("button", { name: "Log in" }).click();
  const item = page.getByTestId("users").getByRole("listitem").filter({ hasText: bob.email });
  await expect(item).toContainText("Has a PIN");
  const setPin = async () => {
    await item.getByRole("button", { name: "Change Bob" }).click();
    await page.getByRole("menuitem", { name: "Set PIN…" }).click();
    return page.getByRole("dialog");
  };
  await (await setPin()).getByRole("button", { name: "Remove PIN" }).click();
  await expect(item).toContainText("PIN not chosen yet");
  await (await setPin()).getByRole("checkbox", { name: "No PIN" }).click();
  await page.getByRole("button", { name: "Set PIN", exact: true }).click();
  await expect(item).toContainText("No PIN");
  await item.getByRole("link", { name: "Bob" }).click();
  await expect(page.getByText("No PIN", { exact: true })).toBeVisible();
  await page.goBack();

  await page.getByRole("radio", { name: "Email and password" }).click();
  await expect(item).not.toContainText("PIN");
  await signOut(page);
  await expect(page.getByLabel("Email")).toBeVisible();
  await expect(page.getByRole("button", { name: "Choose a user" })).toHaveCount(0);
  expect((await page.request.put(SETTING, { headers, data: { value: "home" } })).ok()).toBe(true);
});

test("what's typed stays in sight above a phone's keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 664 });
  await page.goto("/login");
  // Chromium has no keyboard here, so this says what iOS would
  const cover = (height: number, offsetTop: number) =>
    page.evaluate(
      ([height, offsetTop]) => {
        const get = (value: number) => ({ configurable: true, get: () => value });
        Object.defineProperty(window.visualViewport, "height", get(height!));
        Object.defineProperty(window.visualViewport, "offsetTop", get(offsetTop!));
        window.visualViewport!.dispatchEvent(new Event("resize"));
      },
      [height, offsetTop]
    );
  const isIn = async (label: string, top: number, bottom: number) => {
    await expect
      .poll(async () => {
        const box = await page.getByLabel(label).boundingBox();
        return box !== null && box.y >= top && box.y + box.height <= bottom;
      })
      .toBe(true);
  };
  await profile(page, ada.name).click();
  await cover(330, 100);
  await isIn("PIN for Ada", 100, 430);
  await page.getByRole("button", { name: "Log in with email" }).click();
  await page.getByLabel("Password").focus();
  await cover(300, 60);
  await isIn("Password", 60, 360);
});

test("an email and a password always work", async ({ page }) => {
  await page.goto("/login");
  await profile(page, ada.name).click();
  await page.getByRole("button", { name: "Log in with email" }).click();
  await page.getByRole("button", { name: "Choose a user" }).click();
  await profile(page, ada.name).click();
  await page.getByRole("button", { name: "Back" }).click();
  await page.getByRole("button", { name: "Log in with email" }).click();
  await page.getByLabel("Email").fill(bob.email);
  await page.getByLabel("Password").fill(bob.password);
  await page.getByRole("button", { name: "Log in" }).click();
  await expect(page).toHaveURL("/library");
});
