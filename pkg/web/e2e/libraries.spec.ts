import { expect, test, type Page } from "@playwright/test";
import { choose, logIn, openMenu } from "./user";

const item = (page: Page, name: string) =>
  page.getByRole("listitem").filter({ has: page.getByText(name, { exact: true }) });

async function openSettings(page: Page, library: string) {
  await page.getByRole("button", { name: `More about ${library}`, exact: true }).click();
  await page.getByRole("menuitem", { name: "Library Settings" }).click();
}

async function create(page: Page, name: string) {
  await page.getByRole("button", { name: "New Library" }).click();
  await page.getByLabel("Name", { exact: true }).fill(name);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(item(page, name)).toBeVisible();
}

test("the logo opens a menu with the libraries", async ({ page }) => {
  await logIn(page);
  await expect(page).toHaveURL("/library");
  await page.goto("/profile");
  const menu = await openMenu(page);
  // Beside the logo, and level with its bottom
  const logo = (await page.getByRole("button", { name: "Menu", exact: true }).boundingBox())!;
  await expect
    .poll(async () => {
      const box = (await menu.boundingBox())!;
      return (
        Math.abs(box.y + box.height - logo.y - logo.height) < 2 && box.x >= logo.x + logo.width
      );
    })
    .toBe(true);

  await menu.getByRole("button", { name: "New Library" }).click();
  const dialog = page.getByRole("dialog", { name: "New Library" });
  await dialog.getByLabel("Name").fill("Opera");
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toBeHidden();
  await menu.getByRole("link", { name: "Opera" }).click();
  await expect(page).toHaveURL(/\/composer$/);
  await expect(menu).toBeHidden();

  await openMenu(page);
  await openSettings(page, "Opera");
  await expect(page).toHaveURL(/\/settings\/general$/);
  await expect(menu).toBeHidden();
  await page.getByRole("button", { name: "Delete…" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page).toHaveURL("/library");
  await expect(item(page, "Opera")).toHaveCount(0);
});

test("a library has pages of its own", async ({ page }) => {
  await logIn(page);
  await create(page, "Jazz");
  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("link")).toHaveCount(0);

  await page.getByRole("link", { name: "Jazz" }).click();
  await expect(page).toHaveURL(/\/lib_[0-9a-z]{26}\/composer$/);
  await expect(nav.getByRole("link")).toHaveText(["Composers", "Works", "Recordings", "Tags"]);
  for (const name of ["Composers", "Recordings", "Tags", "Works"]) {
    await nav.getByRole("link", { name }).click();
    await expect(page.getByRole("heading", { name })).toBeVisible();
    await expect(nav.locator("[aria-current=page]")).toHaveText(name);
    await expect(page.locator("body")).not.toContainText("Jazz");
  }

  await page.goBack();
  await expect(page).toHaveURL(/\/tag$/);

  // No other page leaves the library, even after a refresh
  for (const [name, url] of [
    ["Profile", "/profile"],
    ["Server Settings", "/settings/user"],
  ] as const) {
    await choose(page, name);
    await expect(page).toHaveURL(url);
    await page.reload();
    await expect(nav.getByRole("link", { name: "Works" })).toBeVisible();
  }
  await nav.getByRole("link", { name: "Works" }).click();
  await expect(page).toHaveURL(/\/lib_[0-9a-z]{26}\/work$/);
  await page.goto("/library");
  await expect(nav.getByRole("link")).toHaveCount(4);

  // Until there's another one, or it's gone
  await create(page, "Blues");
  const works = nav.getByRole("link", { name: "Works" });
  const jazz = await works.getAttribute("href");
  await page.getByRole("link", { name: "Blues" }).click();
  await expect(works).not.toHaveAttribute("href", jazz!);
  await page.goto("/library");
  await expect(works).not.toHaveAttribute("href", jazz!);
  await openSettings(page, "Blues");
  await page.getByRole("button", { name: "Delete…" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(nav.getByRole("link")).toHaveCount(0);

  await page.goto("/lib_01j5kq8x4v3nz9c0h2m6p7r8s0");
  await expect(page.getByRole("alert")).toHaveText("No such library");
});

test("a library has settings of its own", async ({ page }) => {
  await logIn(page);
  await create(page, "Chamber");
  await openSettings(page, "Chamber");
  await expect(page).toHaveURL(/\/lib_[0-9a-z]{26}\/settings\/general$/);
  await expect(page.getByRole("heading", { name: "Library Settings" })).toBeVisible();

  const name = page.getByLabel("Name", { exact: true });
  await expect(name).toHaveValue("Chamber");
  await name.fill("Chamber Music");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(name).toHaveValue("Chamber Music");
  await expect(page.getByRole("status")).toHaveText("Saved.");

  const folder = page.getByLabel("Music folder");
  await expect(folder).toHaveValue("");
  const missing = page.getByText("Nothing plays until you set its folder");
  await expect(missing).toBeVisible();
  await folder.fill("nowhere/at/all");
  await page.getByRole("button", { name: "Save Folder" }).click();
  await expect(page.getByRole("alert")).toHaveText("There's no such folder in the media root");
  // The media root itself
  await folder.fill("");
  await page.getByRole("button", { name: "Save Folder" }).click();
  await expect(missing).toBeHidden();
  await page.reload();
  await expect(folder).toHaveValue("");
  await expect(missing).toBeHidden();

  await page.getByRole("button", { name: "Fork…" }).click();
  await page.getByRole("button", { name: "Fork", exact: true }).click();
  await expect(page).toHaveURL("/library");
  await expect(item(page, "Chamber Music (fork)")).toBeVisible();
  // It has the same music folder. Other libraries have none
  await expect(item(page, "Chamber Music (fork)")).not.toContainText("set its music folder");

  await openSettings(page, "Chamber Music");
  await page.getByRole("button", { name: "Replace with…" }).click();
  await page.getByRole("radio", { name: "Chamber Music (fork)" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Replace" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(name).toHaveValue("Chamber Music");

  await page.getByRole("button", { name: "Delete…" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page).toHaveURL("/library");
  await expect(item(page, "Chamber Music")).toHaveCount(0);
});

test("a library has attributes of its own", async ({ page }) => {
  await logIn(page);
  await create(page, "Brass");
  await openSettings(page, "Brass");
  await page.getByRole("link", { name: "Attributes" }).click();
  const own = page.getByRole("list", { name: "Attributes" }).getByRole("listitem");
  const builtIn = page.getByRole("list", { name: "Built in" }).getByRole("listitem");
  await expect(own.filter({ hasText: "_conductor" })).toBeVisible();
  await expect(builtIn.filter({ hasText: "MusicBrainz Work" })).toBeVisible();
  await expect(builtIn.getByRole("button")).toHaveCount(0);

  await page.getByRole("button", { name: "New attribute" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("Éditions Nº");
  await expect(dialog.getByLabel("Slug")).toHaveValue("_editions_n");
  await dialog.getByLabel("Slug").fill("_conductor");
  await dialog.getByRole("checkbox", { name: "Works" }).click();
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog.getByRole("alert")).toBeVisible();
  await dialog.getByLabel("Slug").fill("_edition");
  await dialog.getByRole("checkbox", { name: "Show in lists" }).click();
  await dialog.getByLabel("List format").fill("Ed. {}");
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toBeHidden();
  const edition = own.filter({ hasText: "_edition" });
  await expect(edition).toContainText("Text · Works · In lists");

  await edition.getByRole("button", { name: /^Edit/ }).click();
  await expect(dialog.getByLabel("Slug")).toHaveCount(0);
  await dialog.getByLabel("Name").fill("Edition");
  await dialog.getByRole("checkbox", { name: "Show in lists" }).click();
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(edition).toHaveText(/^Edition_editionText · Works$/);

  await edition.getByRole("button", { name: "Delete Edition" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("Nothing uses it.");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("alertdialog")).toBeHidden();
  await expect(edition).toHaveCount(0);
});

test("a library with a problem doesn't hide the others", async ({ page }) => {
  await page.route("**/api/v1/library/search?*", (route) => {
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
  await page.getByRole("button", { name: "More about lib_x" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Replace with…", "Delete…"]);
});

test("the favorite library opens first", async ({ page }) => {
  // Not a real one, because it would be the favorite in the other tests too
  const library = { name: "Jazz", created_at: "2026-12-25T00:00:00Z", forked_from: null };
  const jazz = {
    id: "lib_01j5kq8x4v3nz9c0h2m6p7r8s0",
    library,
    problem: null,
    favorite: false,
    media_root_subpath: null,
  };
  const opera = { ...jazz, id: "lib_opera", library: { ...library, name: "Opera" } };
  await page.route("**/api/v1/library/search?*", (route) =>
    route.fulfill({ json: { records: [opera, jazz], next_cursor: null } })
  );
  await page.route(`**/api/v1/{,admin/}library/${jazz.id}{,/**}`, (route) => {
    if (route.request().method() === "PATCH") Object.assign(jazz, route.request().postDataJSON());
    const url = route.request().url();
    if (url.endsWith("/config")) return route.fulfill({ json: { attrs: [] } });
    const list = url.includes("/search");
    return route.fulfill({ json: list ? { records: [], next_cursor: null } : jazz });
  });
  await logIn(page);
  await expect(page).toHaveURL("/library");
  const star = item(page, "Jazz").getByRole("img", { name: "Favorite" });
  const toggle = async (name: string) => {
    await page.getByRole("button", { name: "More about Jazz" }).click();
    await page.getByRole("menuitem", { name }).click();
  };
  await expect(star).toBeHidden();
  const items = page.getByTestId("libraries").getByRole("listitem");
  await expect(items).toHaveText([/Opera/, /Jazz/]);
  await toggle("Make Favorite");
  await expect(star).toBeVisible();
  await expect(items).toHaveText([/Jazz/, /Opera/]);

  await page.goto("/");
  await expect(page).toHaveURL(`/${jazz.id}/composer`);
  await page.goto("/library");
  await toggle("Remove Favorite");
  await expect(star).toBeHidden();
  await page.goto("/");
  await expect(page).toHaveURL("/library");
});
