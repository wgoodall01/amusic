# amusic

A music library built around compositions and recordings, not albums. It runs as one container on a
home server. [README.md](README.md) says how to run it, and how logins and data work.

## Packages

- [`pkg/api`](pkg/api/CLAUDE.md): the API server, in Rust, with SQLite.
- [`pkg/web`](pkg/web/CLAUDE.md): the web app, a TanStack Start SPA that builds to static files.
- [`prototype`](prototype/README.md): the design of the metadata and the queries, with the Python scripts
  that proved it. Read this before working on compositions, recordings, tags or queries.

`data` is scratch space, and holds somebody's real library. It's not in git: never commit anything from
it, and ask before deleting any of it.

## Code style

- **Narrow, deep modules.** A small public interface with a lot behind it. If callers have to know how a
  module works, or call several of its functions in the right order, the interface is too wide.
- **No "holding it wrong".** A module that manages state upholds its own invariants, and no use of its
  public interface can break them. Make misuse impossible with types, visibility and ownership before
  reaching for a check, and a check before a comment.
- **Be reasonable.** Expect a few requests a second, from a few clients on the local network, and
  libraries of about 100,000 tracks. Choose the simple thing that works at that size. Don't build for
  scale, configurability or futures that nobody asked for.
- **The backend must be tidy. The frontend can tolerate a little mess.** The backend looks after
  people's data, and everything else is built on it.

## Working here

[mise](https://mise.jdx.dev) installs every tool but Docker, at the versions in `mise.toml`: `mise install`.
Add new tools there, with an exact version. Use Bun, not Node or npm.

Everything runs from the root, with `make`:

| | |
|---|---|
| `make dev` | Both servers, on http://localhost:3000 |
| `make check` | Formatting, lints and types |
| `make fmt` | Fixes the formatting |
| `make test` | The API's tests |
| `make e2e` | The web app and the API, in a headless browser |
| `make e2e-docker` | The same against the container, and tests of the container itself. Needs Docker, and is slow |
| `make gen` | Regenerates the web app's API client |
| `make test-prototype` | The prototype's tests |

Before committing, run `make check test`, and `make e2e` if the app's behavior changed. After changing an
endpoint, run `make gen` too and commit the result, or CI fails.
