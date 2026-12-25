import { expect, test, type Page } from "@playwright/test";
import { logIn } from "./user";

const item = (page: Page, name: string) =>
  page.getByRole("listitem").filter({ has: page.getByText(name, { exact: true }) });

async function choose(page: Page, library: string, action: string) {
  await page.getByRole("button", { name: `Change ${library}`, exact: true }).click();
  await page.getByRole("menuitem", { name: action }).click();
}

async function create(page: Page, name: string) {
  await page.getByRole("button", { name: "New library" }).click();
  await page.getByLabel("Name", { exact: true }).fill(name);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(item(page, name)).toBeVisible();
}

test("an admin manages libraries", async ({ page }) => {
  await logIn(page);
  await create(page, "Opera");

  await choose(page, "Opera", "Rename");
  await page.getByLabel("Name", { exact: true }).fill("Opera & Lieder");
  await page.getByRole("button", { name: "Rename" }).click();
  await expect(item(page, "Opera & Lieder")).toBeVisible();
  await expect(item(page, "Opera")).toBeHidden();

  await choose(page, "Opera & Lieder", "Fork");
  await expect(page.getByLabel("Name", { exact: true })).toHaveValue("Opera & Lieder (fork)");
  await page.getByLabel("Name", { exact: true }).fill("Experiment");
  await page.getByRole("button", { name: "Fork" }).click();
  await expect(item(page, "Experiment")).toBeVisible();

  await choose(page, "Opera & Lieder", "Replace");
  const replace = page.getByRole("dialog").getByRole("button", { name: "Replace" });
  await expect(replace).toBeDisabled();
  await page.getByRole("radio", { name: "Experiment" }).click();
  await replace.click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(item(page, "Opera & Lieder")).toBeVisible();

  await choose(page, "Experiment", "Delete");
  await page.getByRole("button", { name: "Delete" }).click();
  await expect(item(page, "Experiment")).toBeHidden();
});

test("a library has pages of its own", async ({ page }) => {
  await logIn(page);
  await create(page, "Jazz");
  const nav = page.getByRole("navigation");
  await expect(nav.getByRole("link")).toHaveText(["Libraries", "Settings", "Profile"]);

  await page.getByRole("link", { name: "Jazz" }).click();
  await expect(page).toHaveURL(/\/lib_[0-9a-z]{26}\/composer$/);
  await expect(nav.getByRole("link")).toHaveText([
    "Composers",
    "Works",
    "Releases",
    "Tags",
    "Playlists",
    "Libraries",
    "Settings",
    "Profile",
  ]);
  for (const name of ["Composers", "Releases", "Tags", "Playlists", "Works"]) {
    await nav.getByRole("link", { name }).click();
    await expect(page.getByRole("heading", { name })).toBeVisible();
    await expect(nav.locator("[aria-current=page]")).toHaveText(name);
    await expect(page.locator("body")).not.toContainText("Jazz");
  }

  await page.goBack();
  await expect(page).toHaveURL(/\/playlist$/);
  await nav.getByRole("link", { name: "Libraries" }).click();
  await expect(page).toHaveURL("/library");
  await expect(nav.getByRole("link")).toHaveCount(3);

  await page.goto("/lib_01j5kq8x4v3nz9c0h2m6p7r8s0");
  await expect(page.getByRole("alert")).toHaveText("No such library");
});

test("a library with a problem doesn't hide the others", async ({ page }) => {
  await page.route("**/api/v1/libraries/search?*", (route) => {
    const library = { name: "Fine", created_at: "2026-12-25T00:00:00Z", forked_from: null };
    const records = [
      { id: "lib_x", library: null, problem: "newer" },
      { id: "lib_y", library, problem: null },
    ];
    return route.fulfill({ json: { records, next_cursor: null } });
  });
  await logIn(page);
  await expect(item(page, "lib_x")).toContainText("newer version");
  await expect(page.getByRole("link", { name: "Fine" })).toBeVisible();
  await expect(page.getByRole("link", { name: "lib_x" })).toBeHidden();
});

test("the favorite library opens first", async ({ page }) => {
  // Not a real one, because it would be the favorite in the other tests too
  const library = { name: "Jazz", created_at: "2026-12-25T00:00:00Z", forked_from: null };
  const jazz = { id: "lib_01j5kq8x4v3nz9c0h2m6p7r8s0", library, problem: null, favorite: false };
  const opera = { ...jazz, id: "lib_opera", library: { ...library, name: "Opera" } };
  await page.route("**/api/v1/libraries/search?*", (route) =>
    route.fulfill({ json: { records: [opera, jazz], next_cursor: null } })
  );
  await page.route(`**/api/v1/{,admin/}libraries/${jazz.id}{,/**}`, (route) => {
    if (route.request().method() === "PATCH") Object.assign(jazz, route.request().postDataJSON());
    const list = route.request().url().includes("/search");
    return route.fulfill({ json: list ? { records: [], next_cursor: null } : jazz });
  });
  await logIn(page);
  await expect(page).toHaveURL("/library");
  const star = page.getByRole("button", { name: "Favorite Jazz" });
  await expect(star).toHaveAttribute("aria-pressed", "false");
  const items = page.getByTestId("libraries").getByRole("listitem");
  await expect(items).toHaveText([/Opera/, /Jazz/]);
  await star.click();
  await expect(star).toHaveAttribute("aria-pressed", "true");
  await expect(items).toHaveText([/Jazz/, /Opera/]);

  await page.goto("/");
  await expect(page).toHaveURL(`/${jazz.id}/composer`);
  await page.getByRole("link", { name: "Libraries" }).click();
  await expect(page).toHaveURL("/library");
  await star.click();
  await expect(star).toHaveAttribute("aria-pressed", "false");
  await page.goto("/");
  await expect(page).toHaveURL("/library");
});
