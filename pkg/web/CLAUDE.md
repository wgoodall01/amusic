# pkg/web

The web app: React, TanStack Start, Router and Query, built with Vite and Bun. It's an SPA that builds to
static files. There is no server rendering and no server code, so don't use TanStack's server functions.

## Layout

|                                   |                                                                       |
| --------------------------------- | --------------------------------------------------------------------- |
| `src/routes/`                     | The pages. The file name is the address.                              |
| `src/routes/_app/`                | Pages that need a login. `_app.tsx` sends everyone else to `/login`.  |
| `src/routes/_app/lib_{$library}/` | Pages in a library, whose id is `lib_` and the param.                 |
| `src/routes/_app/settings/`       | The tabs in Server Settings. `settings_/` has pages without the tabs. |
| `src/routes/_app/lib_*/settings/` | The tabs in Library Settings.                                         |
| `src/routes/reset.tsx`            | Where an invitation or a password reset link leads.                   |
| `src/routes/login.tsx`            | Both login screens: the setting `auth.login_screen` says which one.   |
| `src/pin.tsx`                     | Choosing a PIN, and typing it.                                        |
| `src/users.tsx`                   | The dialogs for managing users.                                       |
| `src/sessions.tsx`                | The list of someone's sessions, for admins and for Profile.           |
| `src/auth.ts`                     | The session token: `useToken`, `setToken`, and logging out on a 401.  |
| `src/home.tsx`                    | The libraries, Profile and Server Settings: what the logo opens.      |
| `src/sidebar.tsx`, `src/page.tsx` | What every page has around it.                                        |
| `src/attrs.tsx`                   | The library's attributes, and how to show their values.               |
| `src/music.tsx`                   | Rows, badges, facts and links for what's in a library.                |
| `src/rows.tsx`                    | The line of a work or a recording, in every list.                     |
| `src/menu.tsx`                    | The three dots, and `GoTo`: to the work, recording, composer, artist. |
| `src/parts.tsx`                   | A work's recordings, and its parts with the tracks of the chosen one. |
| `src/player.tsx`                  | `usePlayer`, playing something, and the Play buttons and menus.       |
| `src/player_stream.ts`            | What the players are doing, which the server says as it happens.      |
| `src/live.ts`                     | Server-sent events, and connecting again.                             |
| `src/log_stream.ts`               | The server's log, without gaps.                                       |
| `src/local_player.ts`             | Plays music in this tab, as the player called This Device.            |
| `src/player_panel.tsx`            | The player: what's on, its controls and queue, and the bar on phones. |
| `src/track.tsx`                   | A track that plays when it's tapped.                                  |
| `src/kind.ts`                     | The kinds of things in a library, with their names and icons.         |
| `src/search.tsx`                  | `SearchBox`, and `usePages` and `Results` for lists with pages.       |
| `src/form.tsx`                    | Form fields and error messages.                                       |
| `src/components/ui/`              | shadcn/ui's components, which are ours to change.                     |
| `src/router.tsx`                  | Sets up the router, and a query cache for each login.                 |
| `src/api_client/`                 | Generated from the API's OpenAPI spec. Never edit it.                 |
| `src/routeTree.gen.ts`            | Generated from `src/routes`. Never edit it.                           |
| `public/`                         | The manifest, and links to the icons in `assets/generated`.           |
| `e2e/`                            | Tests in a headless browser.                                          |

## Conventions

- Call the API only through `src/api_client`, with TanStack Query: `useQuery(queryGetMe())`, or
  `useMutation({ ...mutationCreateSession(), onSuccess })`. The client adds the token by itself.
- Requests go to `/api/...` on the same origin. Vite passes them on in development, and Caddy does in the
  container.
- If the client is missing something, change `pkg/api` and run `make codegen`. Both generated files are
  committed.
- A new page goes in `src/routes/_app/`, unless it has to work without a login.
- To log in or out, call `setToken`, and let the routes react to it. Don't navigate by hand.
- The prefix of an id says which page it has: `lib_{$library}/wrk_{$work}.tsx` is for `wrk_...`. Link with
  `useLinkTo()`, which takes a whole id. The library's id is the only one that another may follow in an
  address: a part of a work is at `/lib_.../wrk_<part>`, never `/wrk_<work>/wrk_<part>`.
- One request has all that a page needs. An answer about a work has its `path`, from the whole work down,
  so don't ask for its parents one by one. If something's missing, add it to the API.
- Get a list with `usePages`, which is TanStack's `useInfiniteQuery` over the generated client. Don't use
  the generated `...InfiniteOptions`: their types don't work with our version of TanStack Query.
- Import from `src` as `@/...`.
- Bun runs everything, and runs TypeScript as it is: write scripts in TypeScript, with Bun's own APIs.
  Don't add Node, `tsx` or a build step for them.
- `/login?returnTo=/...` leads back to a page. Only `safeReturnTo` decides whether it may.

## Looks

- Components are shadcn/ui on Base UI, from preset `b2N5XJhI7E`, with Phosphor icons. Look there before
  making your own, and add one with `bunx --bun shadcn@latest add NAME`, in this folder.
- They're made for fingers, on a large iPad. We changed these in `src/components/ui`, so don't overwrite
  them: buttons, inputs and menu items are a step taller than shadcn's. A new component has to fit in.
  Checkboxes, radio dots and switches are shadcn's own size.
- To choose one of a few things, use `RadioCard` from `src/form.tsx`, never a bare radio button. All of
  the card can be tapped. A checkbox has no card: use `CheckField`.
- Where something scrolls inside a page, use `ScrollFade` from `src/components/scroll_fade.tsx`, so that nothing
  looks cut off at the edges.
- Divide a page with `Sections` and `Section` from `src/page.tsx`, not with cards.
- Render what's in a dialog only while it's open: `{open && <InviteDialog />}`. Otherwise it's there from
  the start, runs its effects, and still has what was typed or shown last time.
- For something to copy, use `CopyField`. Browsers have no `navigator.clipboard` over plain HTTP.
- On a phone (narrower than `md`), the sidebar is a bar along the bottom. Anything at the edge of the screen has
  to leave room for `env(safe-area-inset-*)`.
- iOS puts its keyboard over the page. `useAboveKeyboard` says what's left, and `Welcome` centers itself in that.
- A page about one thing says what it is under its name: give `Page` a `kind`. A kind always has the same
  icon, from `src/kind.ts`. Under the name is a single line, never
  more: "Track · of Eleanor Rigby, in Revolver". If there's no room, it scrolls sideways.
- _In_ means "this is my parent, of the same type", with the whole path: "Work part · in Die Walküre › Akt I".
  _Of_ strictly means "this is a recording of that". Never use either for anything else. `Relations` writes them.
- This Device is a player in the browser, that the server doesn't know about. It needs only `read`, always plays
  `transcode.ogg`, and keeps its queue in the tab. It has two audio elements, so that the next track is ready
  when one ends. Safari only lets an element play by itself after one tap has started it, which `unlock` is for:
  call it before anything asynchronous.
- A player with `requires_wake` is asleep. It's last in the list, and a tap only wakes it. If it's the chosen one,
  it counts as not there until it wakes up.
- The player is down the right of every page, with a divider to resize it. Below `lg` there's no room, so it's
  a page itself, at `/player`. From `lg` up, the page and
  the player each scroll by themselves, and the window never does. Below it, the window scrolls.
- What a play button queues depends on the page: all of the work, recording or tag that it's
  about, from what was tapped. For a composer, that's only what they composed. "Play next" and "Play last" add only the thing itself.
  The server shuffles, and keeps each performance whole unless there's only one.
- Wherever a work or a recording is shown, it has a `MoreMenu` that ends with `GoTo`. "Go to Work" on a work,
  or "Go to Recording" on a recording, always opens its own page. The API works out where the rest
  leads, when the menu opens. If there are several places, they're in a submenu.
- Don't depend on hovering.
- The page can't be zoomed by pinching, as in an app. `__root.tsx` and `styles.css` see to it.
- The app has to work without the internet. Fonts, icons, scripts and the rest are installed from npm and
  built in, never loaded from a CDN or another site. A browser test checks this.
- Use the theme's colors, such as `text-muted-foreground`, and no others.

## Type

Names are in the display face, `font-display`. Labels are in IBM Plex Sans, like everything else.

|                                                                          |                             |
| ------------------------------------------------------------------------ | --------------------------- |
| The name of what a page is about: "Gustav Mahler", "Symphony No. 4"      | `font-display`, 4xl         |
| The name of what's playing, in the player                                | `font-display`, 2xl         |
| "amusic", where you log in                                               | `font-display`, 5xl         |
| What a page is for: "Library Settings", "Profile"                        | Plex, 3xl, medium           |
| The title of a dialog, card or section: "Recordings", "Delete Library?"  | Plex, lg, medium            |
| The title of a list in the player or a popover: "Queue", "Group Players" | Plex, base, medium          |
| A name in a list, a button or a sentence                                 | Plex, as the text around it |

- `Page` chooses for you: with a `kind`, its title is a name.
- The pages in the sidebar show no title (`hideTitle`), since the sidebar says where you are.
- Never use the display face below `text-2xl`, or in bold: Ysabeau only has the weight 400 here.
- `font-heading` is what shadcn's components ask for. It's Plex, so a new one needs no change.
- Both fonts come from npm.

## No slopheads

What is a slophead? LLMs love putting one- or two-sentence tautological subheadings everywhere in the
UI. You are to avoid this. If there's any explanatory text, it had better inform the user of something
they couldn't otherwise obviously figure out.

BAD:

> **Users**
> The users in the app, their roles, and how to invite them

GOOD:

> **Replace With**
> Replace the contents of this library with the contents of another. The current version of this library
> is moved to the trash.

When you do add explanatory text, use simple, clear sentences, with precise action verbs.

## Build and test

```sh
make dev        # with the API, on http://localhost:3000
make build-web  # build, to dist/client
make lint-web   # oxfmt, oxlint and tsc
make e2e        # the browser tests
```

- The browser tests start their own servers with no data, so they can run beside `make dev`. The `setup`
  project runs first and creates the user in `e2e/user.ts`, and `logIn(page)` logs in as them.
  `home_screen.spec.ts` changes how everyone logs in, so it runs last.
- The same tests run against the container, so don't depend on the development server.
- Find things by label, role or `data-testid`.
- The tests' server never looks for speakers. `e2e/player.spec.ts` answers for it, with a stream of its own.
- There are no unit tests. Test what a person would see.
