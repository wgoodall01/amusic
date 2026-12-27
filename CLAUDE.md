# amusic

A music library built around works and recordings, not albums. It runs as one container on a
home server. [README.md](README.md) says how to run it, and how logins and data work.

## Packages

- [`pkg/api`](pkg/api/CLAUDE.md): the API server, in Rust, with SQLite.
- [`pkg/web`](pkg/web/CLAUDE.md): the web app, a TanStack Start SPA that builds to static files.
- [`METADATA_GUIDE.md`](METADATA_GUIDE.md): how to tag music. The agents that tag it are given this file.
- [`prototype`](prototype/README.md): the design of the metadata and the queries, with the Python scripts
  that proved it. Read this before changing works, recordings, tags or queries.

`assets/logo.svg` is the logo, in black. `make assets` makes everything else from it: the variants in
`assets/generated`, never edited by hand. `pkg/web/public` has links to the ones that the web app serves.

`data` is scratch space, and `_data` is what `make dev` uses. Both hold somebody's real library. They're
not in git: never commit anything from them, and ask before deleting any of it.

## Code style

- **Narrow, deep modules.** A small public interface with a lot behind it. If callers have to know how a
  module works, or call several of its functions in the right order, the interface is too wide.
- **No "holding it wrong".** A module that manages state upholds its own invariants, and no use of its
  public interface can break them. Make misuse impossible with types, visibility and ownership before
  reaching for a check, and a check before a comment.
- **Collections are named in the singular.** Whatever holds many of a thing, in API paths (`/work/{work_id}`,
  `/work/search`), in the web app's routes (`/settings/user`) and in the database (`work`, `api_key`). Never
  `/works`. What isn't a collection can be plural, such as `/settings`.
- **Names of several words are in `snake_case`**: API paths and fields, the web app's addresses
  (`/settings/api_key`), tables, and files (`player_panel.tsx`). Never `api-key`. What others named keeps its
  name, such as shadcn's `alert-dialog.tsx`.
- **Be reasonable.** Expect a few requests a second, from a few clients on the local network, and
  libraries of about 100,000 tracks. Choose the simple thing that works at that size. Don't build for
  scale, configurability or futures that nobody asked for.
- **The backend must be tidy. The frontend can tolerate a little mess.** The backend looks after
  people's data, and everything else is built on it.

## Building and testing

[mise](https://mise.jdx.dev) installs every tool but Docker and ffmpeg, at the versions in `mise.toml`:
`mise install`. For ffmpeg: `brew install ffmpeg`.
Add new tools there, with an exact version. For JavaScript and TypeScript, use only Bun: never Node, npm
or npx.

Everything runs from the root, with `make`:

| | |
|---|---|
| `make build` | Builds the API and the web app. One of them: `build-api`, `build-web` |
| `make dev` | Runs both, on http://localhost:3000, and reloads the web app and rebuilds the API as they change. `HOST=::` lets other devices in. Each restart of the API turns Sonos off |
| `make lint` | Everything below, changing nothing. One of them: `lint-api`, `lint-web`, `lint-scripts` |
| | Rust: `rustfmt`, and `clippy` with warnings as errors |
| | TypeScript: `oxfmt`, `oxlint` and `tsc` |
| | Shell scripts: `shellcheck` |
| `make fmt` | Formats the Rust and the TypeScript |
| `make test` | The API's tests, in about a second |
| `make e2e` | The web app and the API together, in a headless browser |
| `make codegen` | Writes the OpenAPI spec from the Rust code, and the web app's API client from that |
| `make assets` | Makes the logo's variants and the app's icons from `assets/logo.svg` |
| `make docker` | Builds the container image, `amusic` |
| `make e2e-docker` | Builds the image, and tests it: the same browser tests, then the container itself. Slow |
| `make test-prototype` | The prototype's tests |

- Before committing, run `make lint test`, and `make e2e` if the app's behavior changed.
- After changing an endpoint, run `make codegen` and commit what changes. The generated client is in git so
  that neither package needs the other to build.
- CI runs `lint`, `test` and `e2e-docker`, and fails if generated files are out of date. It publishes the
  image from `main` and `v*` tags.
