import { expect, test, type Browser, type Page } from "@playwright/test";
import { choose, openMenu, fillIn, logIn } from "./user";

async function openSettings(page: Page) {
  await logIn(page);
  await choose(page, "Server Settings");
  await expect(page).toHaveURL("/settings/user");
}

/** Invites someone, and returns their link. */
async function invite(page: Page, name: string, email: string) {
  await page.getByRole("button", { name: "Invite user" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill(name);
  await dialog.getByLabel("Email").fill(email);
  await page.getByRole("button", { name: "Create link" }).click();
  const link = await page.getByRole("textbox", { name: "Link" }).inputValue();
  await page.getByRole("button", { name: "Done" }).click();
  return link;
}

/** Their own browser. */
async function openAs(browser: Browser, address: string) {
  const page = await (await browser.newContext()).newPage();
  await page.goto(address);
  return page;
}

async function choosePassword(page: Page, password: string, button: string) {
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByLabel("Confirm password").fill(password);
  await page.getByRole("button", { name: button }).click();
  await expect(page).toHaveURL("/login");
}

test("an invited user chooses a password, and manages their own account", async ({
  page,
  browser,
}) => {
  const email = "grace@example.com";
  await openSettings(page);
  const link = await invite(page, "grace", email);
  const item = page.getByTestId("users").getByRole("listitem").filter({ hasText: email });
  await expect(item).toContainText("Invited");

  const theirs = await openAs(browser, link);
  await expect(theirs.getByRole("heading", { name: "Welcome, grace" })).toBeVisible();
  await theirs.getByLabel("Name").fill("Grace");
  await theirs.getByLabel("Password", { exact: true }).fill("battery staple");
  await theirs.getByLabel("Confirm password").fill("battery stable");
  await theirs.getByRole("button", { name: "Create account" }).click();
  await expect(theirs.getByRole("alert")).toContainText("aren’t the same");
  await choosePassword(theirs, "battery staple", "Create account");
  await fillIn(theirs, "battery staple", email);
  await expect(theirs).toHaveURL("/library");

  // Once
  const again = await openAs(browser, link);
  await expect(again.getByRole("alert")).toContainText("already been used");

  // They aren't an admin
  await theirs.goto("/settings/user");
  await expect(theirs.getByRole("alert")).toHaveText("Only an admin can change these.");
  await expect(theirs.getByRole("link", { name: "Users" })).toHaveCount(0);
  await expect(theirs.getByTestId("users")).toHaveCount(0);

  const menu = await openMenu(theirs);
  await expect(menu.getByRole("link", { name: "Profile" })).toBeVisible();
  await expect(menu.getByRole("link", { name: "Server Settings" })).toHaveCount(0);
  await expect(menu.getByRole("button", { name: "New Library" })).toHaveCount(0);
  await menu.getByRole("link", { name: "Profile" }).click();
  await expect(menu).toBeHidden();
  await expect(theirs.getByLabel("Name")).toHaveValue("Grace");
  await expect(theirs.getByText("Permissions: Read, Play")).toBeVisible();
  await expect(theirs.getByTestId("sessions").getByRole("listitem")).toHaveCount(1);
  await expect(theirs.getByTestId("sessions")).toContainText("This session");

  // An email needs the password, and a name doesn't
  await theirs.getByLabel("Name").fill("Grace H.");
  await theirs.getByRole("button", { name: "Save" }).click();
  await expect(theirs.getByRole("status")).toHaveText("Saved.");
  await theirs.getByLabel("Email").fill("hopper@example.com");
  await theirs.getByLabel("Current password, to change your email").fill("battery staple");
  await theirs.getByRole("button", { name: "Save" }).click();
  await expect(theirs.getByLabel("Current password, to change your email")).toHaveCount(0);

  await theirs.getByLabel("Current password").fill("battery staple");
  await theirs.getByLabel("New password", { exact: true }).fill("something new");
  await theirs.getByLabel("Confirm new password").fill("something new");
  await theirs.getByRole("button", { name: "Change password" }).click();
  await expect(theirs).toHaveURL(/\/login/);
  await fillIn(theirs, "something new", "hopper@example.com");
  await expect(theirs).toHaveURL("/profile");
});

test("an admin manages a user", async ({ page, browser }) => {
  const email = "alan@example.com";
  await openSettings(page);
  await page.getByRole("button", { name: "Invite user" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("Alan");
  await dialog.getByLabel("Email").fill(email);
  await dialog.getByText("Set password").click();
  await dialog.getByLabel("Password", { exact: true }).fill("battery staple");
  await page.getByRole("button", { name: "Create user" }).click();
  await page.getByRole("link", { name: "Alan" }).click();
  await expect(page.getByRole("heading", { name: "Alan" })).toBeVisible();
  await expect(page.getByText("Not logged in anywhere.")).toBeVisible();

  const theirs = await openAs(browser, "/login");
  await fillIn(theirs, "battery staple", email);
  await expect(theirs).toHaveURL("/library");

  // Admin means everything
  await page.reload();
  await page.getByRole("checkbox", { name: "Admin" }).click();
  await expect(page.getByRole("checkbox", { name: "Write" })).toBeChecked();
  await page.getByRole("checkbox", { name: "Admin" }).click();
  await page.getByRole("checkbox", { name: "Play" }).click();
  await page.getByLabel("Name").fill("Alan T.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("heading", { name: "Alan T." })).toBeVisible();

  await page.getByTestId("sessions").getByRole("button", { name: "End" }).click();
  await expect(page.getByText("Not logged in anywhere.")).toBeVisible();
  await theirs.reload();
  await expect(theirs).toHaveURL("/login");

  // Without a password, only a link helps
  await page.getByRole("button", { name: "Reset password…" }).click();
  await page.getByRole("button", { name: "Remove password…" }).click();
  await page.getByRole("button", { name: "Remove password", exact: true }).click();
  await expect(page.getByText("has no password")).toBeVisible();
  await fillIn(theirs, "battery staple", email);
  await expect(theirs.getByRole("alert")).toBeVisible();
  await page.getByRole("button", { name: "Password reset link…" }).click();
  await page.getByRole("button", { name: "Create link" }).click();
  await theirs.goto(await page.getByRole("textbox", { name: "Link" }).inputValue());
  await page.getByRole("button", { name: "Done" }).click();
  await expect(theirs.getByRole("heading", { name: "Reset your password" })).toBeVisible();
  await choosePassword(theirs, "something new", "Reset password");
  await fillIn(theirs, "something new", email);
  await expect(theirs).toHaveURL("/library");

  await page.getByRole("button", { name: "Disable…" }).click();
  await page.getByRole("button", { name: "Disable", exact: true }).click();
  await expect(page.getByText("Disabled", { exact: true })).toBeVisible();
  await theirs.reload();
  await expect(theirs).toHaveURL("/login");
  await page.getByRole("button", { name: "Enable" }).click();
  await expect(page.getByText("Disabled", { exact: true })).toHaveCount(0);

  await page.getByRole("button", { name: "Delete…" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page).toHaveURL("/settings/user");
  await expect(page.getByTestId("users")).not.toContainText(email);
});

test("an admin issues API keys", async ({ page, request }) => {
  await openSettings(page);
  await page.getByRole("link", { name: "API Keys" }).click();
  for (const [name, owner] of [
    ["Kitchen", "Service Account"],
    ["Script", "Ada"],
  ] as const) {
    await page.getByRole("button", { name: "Issue key" }).click();
    await page.getByLabel("Name").fill(name);
    if (owner === "Ada") {
      await page.getByRole("combobox", { name: "Owner" }).click();
      await page.getByRole("option", { name: "Ada" }).click();
    }
    await page.getByRole("button", { name: "Issue", exact: true }).click();
    const key = await page.getByLabel("Key", { exact: true }).inputValue();
    await page.getByRole("button", { name: "Done" }).click();
    const row = page.getByRole("row").filter({ hasText: name });
    await expect(row).toContainText(owner);

    const headers = { authorization: `Bearer ${key}` };
    expect((await request.get("/api/v1/me", { headers })).status()).toBe(200);
    await row.getByRole("button", { name: `Delete ${name}` }).click();
    await page.getByRole("button", { name: "Delete", exact: true }).click();
    // An open dialog hides the row too
    await expect(page.getByRole("alertdialog")).toBeHidden();
    await expect(row).toHaveCount(0);
    expect((await request.get("/api/v1/me", { headers })).status()).toBe(401);
  }
});

test("an admin changes advanced settings", async ({ page }) => {
  await openSettings(page);
  await page.getByRole("button", { name: "More settings" }).click();
  await page.getByRole("menuitem", { name: "Advanced Configuration" }).click();
  const id = "password_reset.expiry_ms";
  const entry = page.getByTestId("config").getByRole("listitem").filter({ hasText: id });
  await expect(entry).toContainText("172800000");

  await page.getByRole("button", { name: `Edit ${id}` }).click();
  await page.getByLabel("Value").fill("soon");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("alert")).toContainText("isn't a valid value");
  await page.getByLabel("Value").fill("7200000");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(entry).toContainText("7200000");
  await page.getByRole("button", { name: `Reset ${id}` }).click();
  await expect(entry).toContainText("172800000");
});

test("an admin follows the log", async ({ page, context }) => {
  await openSettings(page);
  await page.getByRole("button", { name: "More settings" }).click();
  await page.getByRole("menuitem", { name: "Logs" }).click();
  await expect(page).toHaveURL("/settings/log");
  const log = page.getByRole("log");
  const status = page.getByRole("status");
  await expect(status).toContainText("Live");
  await expect(log).toContainText("listening on http://");

  // It gets what happens while it's cut off, once it can
  const other = await context.newPage();
  await other.goto("/settings/media_player");
  const restart = async () => {
    const done = other.waitForResponse(/media_player\/restart/);
    await other.getByRole("button", { name: "Restart All" }).click();
    await done;
  };
  const restarts = log.getByRole("button", { name: "route=/api/v1/admin/media_player/restart" });
  const before = await restarts.count();
  await restart();
  await expect(restarts).toHaveCount(before + 1);
  await page.route("**/admin/log?*", (route) => route.abort());
  await restart();
  await expect(status).toContainText("Connecting");
  await restart();
  await page.unroute("**/admin/log?*");
  await expect(restarts).toHaveCount(before + 3);
  await expect(status).toContainText("Live");
  await expect(log).not.toContainText("dropped");

  await restarts.first().click();
  await expect(status).toContainText(`${before + 3} of `);
  await page.getByRole("button", { name: "Stop filtering by route" }).click();
  await page.getByRole("combobox", { name: "Component" }).click();
  await page.getByRole("option", { name: "API: Media" }).click();
  await page.getByLabel("Search the log").fill("nothing like this");
  await expect(log).toHaveText("No lines.");

  // Everything, whatever the filters say
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download" }).click();
  const file = await (await download).createReadStream();
  const lines = (await new Response(file as never).text()).trimEnd().split("\n");
  const seqs = lines.map((line) => JSON.parse(line).seq as number);
  expect(seqs.length).toBeGreaterThan(3);
  expect(seqs).toEqual(seqs.map((_, n) => seqs[0]! + n));
});

test("the tabs scroll sideways on a phone", async ({ page }) => {
  await openSettings(page);
  const tabs = page.getByRole("navigation", { name: "Server Settings" });
  const box = tabs.locator("[data-fade]");
  await expect(box).toHaveAttribute("data-fade", "");
  await page.setViewportSize({ width: 340, height: 700 });
  await expect(box).toHaveAttribute("data-fade", "right");
  const heights = await tabs
    .getByRole("link")
    .evaluateAll((all) => all.map((it) => it.scrollHeight));
  expect(new Set(heights).size).toBe(1);
  // The current one is in view, wherever you come from
  await page.goto("/settings/server");
  await expect(tabs.getByRole("link", { name: "Server", exact: true })).toBeInViewport({
    ratio: 1,
  });
  await expect(box).toHaveAttribute("data-fade", /left/);
});
