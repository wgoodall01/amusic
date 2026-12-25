# amusic

A music library built around compositions and recordings, not albums. The design of the metadata and
the queries, with Python prototypes of both, is in [`prototype`](prototype/README.md). The app is
just starting: so far, a web page that asks the API how it's doing.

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
make check test e2e                          # e2e is in a headless browser
make e2e-docker                              # builds the container, and tests that
```

The web app calls the API with a client in `pkg/web/src/api_client`, which is generated and
committed. After changing an endpoint, run `make gen` and commit what changes. CI fails if you forget.

## Running it

One container has everything. It serves plain HTTP on port 8080, and has no logins yet.

```sh
docker run -d --name amusic --restart unless-stopped -p 127.0.0.1:8080:8080 \
    --user "$(id -u):$(id -g)" \
    -v /srv/amusic:/data/app \
    -v /srv/music:/data/media:ro \
    ghcr.io/wgoodall01/amusic:latest
```

CI publishes `latest` from every push to `main`, and a `v*` tag under its own name. They're for x86-64
only; elsewhere, `make docker` builds one called `amusic`.

- `/data/app` is where the library goes. `--user` has to be someone who can write to it.
- `/data/media` holds the music, in any arrangement. It's only read.

Inside, [Caddy](Caddyfile) serves the web app and passes `/api` to the API server. If either of them
stops, the container does too, and `--restart` starts it again. The container is unhealthy if it can't
use one of the folders.
