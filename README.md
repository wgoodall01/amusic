# amusic

A music library built around compositions and recordings, not albums. The design of the metadata and
the queries, with Python prototypes of both, is in [`prototype`](prototype/README.md). The app is
just starting: so far, it has users and logins, but no music.

| | |
|---|---|
| [`pkg/api`](pkg/api) | The API server, in Rust. |
| [`pkg/web`](pkg/web) | The web app: TanStack Start, built to static files. |
| [`prototype`](prototype/README.md) | The design, the schema, and the scripts that made the first library. |
| `data` | Scratch data. Not in git: it holds somebody's library. |

## Development

Install [mise](https://mise.jdx.dev), which gets every other tool at the right version, except Docker:

```sh
mise install
make dev                                     # http://localhost:3000, and the API's docs at /api/docs
make dev MEDIA_DIR=/Volumes/Music/AJGiTunes  # with real music
make lint test e2e                           # e2e is in a headless browser
make e2e-docker                              # builds the container, and tests that
```

The web app calls the API with a client in `pkg/web/src/api_client`, which is generated and
committed. After changing an endpoint, run `make codegen` and commit what changes. CI fails if you forget.

## Running it

One container has everything. It serves plain HTTP on port 8080.

```sh
docker run -d --name amusic --restart unless-stopped -p 127.0.0.1:8080:8080 \
    --user "$(id -u):$(id -g)" \
    -v /srv/amusic:/data/app \
    -v /srv/music:/data/media:ro \
    ghcr.io/wgoodall01/amusic:latest
```

Then open it, and create the first user, who is an admin. Until there is one, anybody who can open it
can do that.

CI publishes `latest` from every push to `main`, and a `v*` tag under its own name, each for both x86-64
and arm64.

- `/data/app` is where the app keeps its data. `--user` has to be someone who can write to it. The
  container won't start without it.
- `/data/media` holds the music, in any arrangement. It's only read.

Inside, [Caddy](Caddyfile) serves the web app and passes `/api` to the API server. If either of them
stops, the container does too, and `--restart` starts it again. The container is unhealthy if it can't
use one of the folders.

## How the server is put together

| In `pkg/api/src` | |
|---|---|
| `api` | HTTP: a handler takes a request apart, calls one service, and puts together the response. |
| `service` | What the app does: the rules, the permission checks and the transactions. |
| `repo` | All the SQL, with a module for each table. |
| `app.rs` | `App` lasts as long as the server: configuration, settings, and transactions with `txn_app()`. |
| `context.rs` | `Ctx` lasts as long as a request: who is asking, and what they may do. |

Each calls only the one below it. Every function in `service` and `repo` takes a `&Ctx` last, even if it
doesn't use it, and the only way to get a `Ctx` is to authenticate. So one without a `Ctx` is Weird:
anybody can get it to run, and it has to be written with care. Those are for logging in, the first-time
setup, and authenticating itself.

## Data

- `/data/app/amusic.db` holds users, API keys, permissions and settings. Its tables are in
  [`pkg/api/migrations`](pkg/api/migrations), and the server upgrades it when it starts.
- `/data/app/library/SLUG.db` will hold each library, whose slug is its name in URLs. The files in the
  folder are the list of libraries. Nothing makes them yet.

The database code uses [derepo](https://crates.io/crates/derepo), with plain SQL where a join is
better. Ids are derepo's, such as `usr_` and 26 characters, and sort by when they were made.

## Logins

Every request to the API needs `Authorization: Bearer TOKEN`, except the few that log in or ask how the
server is. The token is one of these:

- **A session**, `am_ss_...`, from logging in. It ends 24 hours after its last use. The setting
  `session.expiry_ms` in the `config` table changes that.
- **An API key**, `am_sk_...`, for programs. It never does more than its owner may. A key without an
  owner belongs to no one, and only admins can make those.

Users and keys each have four permissions, for every library: `read`, `write`, `play`, and `admin`,
which includes the others and manages users. There's always at least one admin. Changing a password
ends that user's other sessions.

API keys and session tokens are in `amusic.db` as they are, not hashed, so keep that file private.
