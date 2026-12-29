# amusic

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/generated/logo_on_dark.svg">
  <img src="assets/generated/logo_on_light.svg" alt="The amusic logo" width="128">
</picture>

A music library built around works and recordings, not albums. The design of the metadata and
the queries, with Python prototypes of both, is in [`prototype`](prototype/README.md). The app
shows a library, and plays it on Sonos speakers.

| | |
|---|---|
| [`pkg/api`](pkg/api) | The API server, in Rust. |
| [`pkg/web`](pkg/web) | The web app: TanStack Start, built to static files. |
| [`prototype`](prototype/README.md) | The design, the schema, and the scripts that made the first library. |
| `data` | Scratch data. Not in git: it holds somebody's library. |
| `_data` | What `make dev` uses: `_data/app` and `_data/media`, like `/data` in the container. Not in git either. |

## Development

Install [mise](https://mise.jdx.dev), which gets every other tool at the right version, except Docker and
ffmpeg. On a Mac, `brew install ffmpeg` has all that the server needs:

```sh
mise install
make dev                                     # http://localhost:3000, and the API's docs at /api/docs
make dev HOST=::                             # for other devices on the network too, such as speakers
make dev MEDIA_ROOT=/Volumes/Music           # with real music
make lint test e2e                           # e2e is in a headless browser
make e2e-docker                              # builds the container, and tests that
```

`make dev` turns Sonos off each time the API restarts, which is after every change to its code. Otherwise the
speakers would have to say everything again each time. To use them, turn Sonos on in
Server Settings → Media Players.

The web app calls the API with a client in `pkg/web/src/api_client`, which is generated and
committed. After changing an endpoint, run `make codegen` and commit what changes. CI fails if you forget.

## Running it

One container has everything. It serves plain HTTP on port 8080.

```sh
docker run -d --name amusic --restart unless-stopped --network host \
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
- `/data/media` holds all the music, in any arrangement. The server only reads it, and never
  reads music from anywhere else.

### Speakers

The server looks for Sonos speakers when it starts, until it finds one, which knows the others. They have to
work with the Sonos S2 app. An admin sees what it found in
Server Settings → Media Players, and can make it start over. The speakers fetch the music from the server by
themselves, so they have to be able to reach it. Give the server a
fixed IP address, or set `api.host` to its DNS name: a queue on a speaker has that address in it, and stops
working if it changes.

`--network host` lets the server find them, and tells it the address to give them. Ports 8080 and 8000 have
to be free. Without it, use `-p 8080:8080`, and:

- Under [Settings](#settings), set `api.host` to the NAS's IP address, or a DNS name for it.
  The container only knows its own address.
- For any other port than 8080, such as `-p 9000:8080`, also set `api.port` to 9000.
- In Server Settings → Media Players, enter the IP address of any one speaker, which knows about the others.

On a Mac, the firewall may hide the speakers from the server in development. Enter an address there too. Use
`HOST=::` so that they can reach the server.

Inside, [Caddy](Caddyfile) serves the web app and passes `/api` to the API server. If either of them
stops, the container does too, and `--restart` starts it again. The container is unhealthy if it can't
use one of the folders.

### Settings

Nothing is set with environment variables. An admin changes these under Server Settings → ⋯ → Advanced
Configuration, and they take effect at once. They're in the `config` table of `amusic.db`. If a value there
is invalid, the server logs an error and uses the default.

| Setting | Default | |
|---|---|---|
| `api.host` | the server's IP address | The name or IP address by which speakers reach the server. |
| `api.port` | the server's port: 8080 in the container | The port that goes with it. |
| `api.trust_proxy_headers` | `true` | Whether to believe the `X-Forwarded-*` headers, which say who sent a request and to which address. The container needs them. Turn it off if people reach the server directly. |
| `auth.login_screen` | `credentials` | How people log in: `credentials` asks for an email and a password, and `home` shows [everyone to choose from](#the-home-screen). |
| `library.favorite` | none | The id of the library that opens first. |
| `log.buffer_size_bytes` | 1 MB | How much of the log to keep in memory, for Server Settings → ⋯ → Logs. |
| `log.dir.enabled` | `true` | Whether to write the log to files too. |
| `log.dir.max_file_size` | 10 MB | How big a log file can get, in bytes. Then it's compressed, and there's a new one. |
| `log.dir.max_files` | 10 | How many compressed log files to keep. |
| `media_player.sonos.bootstrap_host` | none | The IP address of any one Sonos speaker, if the server can't find them by itself. |
| `media_player.sonos.discovery` | `true` | Whether to look for Sonos speakers on the network. |
| `media_player.sonos.enabled` | `true` | Whether to use Sonos speakers at all. |
| `media_server.cache_size` | 256 MB | How much converted music to keep, in bytes. With 0, nothing is kept. |
| `password_reset.expiry_ms` | 48 hours | How long a link to accept an invitation or reset a password works. |
| `session.expiry_ms` | 24 hours | How long someone stays logged in after they last used the app. |

The log files are in `logs`, in the app folder: `amusic.log`, and older ones such as
`amusic.log.20261226T201500.123Z.gz`. Each line is JSON, so DuckDB can search all of them:

```sql
SELECT time, level, message, fields, spans
FROM read_ndjson('logs/amusic.log*', union_by_name = true)
WHERE component = 'media_player' ORDER BY time;
```

What the server needs before it can read its settings is on its command line, which the container takes care of:

| Argument | Default | |
|---|---|---|
| `--app-dir FOLDER` | required | Where it keeps its data. |
| `--media-root FOLDER` | required | The folder that has all the music. |
| `--listen ADDRESS:PORT` | `127.0.0.1:8000` | Where it listens. |
| `--public-port PORT` | the port in `--listen` | The port of the web server in front of it. |
| `-c ID=VALUE`, `--config ID=VALUE` | | Saves a setting before it starts. Can be repeated. |

## How the server is put together

| In `pkg/api/src` | |
|---|---|
| `api` | HTTP: a handler takes a request apart, calls one service, and puts together the response. |
| `service` | What the app does: the rules, the permission checks and the transactions. |
| `repo` | All the SQL, with a module for each table. |
| `app.rs` | `App` lasts as long as the server: command line, settings and databases. |
| `context.rs` | `Ctx` lasts as long as a request: who is asking, what they may do, and their transactions. |

Each calls only the one below it. Every function in `service` and `repo` takes a `&Ctx` last, even if it
doesn't use it, and the only way to get a `Ctx` is to authenticate. So one without a `Ctx` is Weird:
anybody can get it to run, and it has to be written with care. Those are for logging in, the first-time
setup, and authenticating itself.

## Data

- `/data/app/amusic.db` holds users, API keys, permissions and settings. Its tables are in
  [`pkg/api/migrations/app`](pkg/api/migrations/app), and the server upgrades it when it starts.
- `/data/app/library/lib_ID.db` is a library, with everything in it. Its tables are in
  [`pkg/api/migrations/library`](pkg/api/migrations/library).

What's said about the music is up to each library. A few attributes are built in: the composer, and ids in
MusicBrainz. The others, such as the conductor, are the library's own. A new library starts with some, and
they can be changed under Library Settings → Attributes.

All music is in one folder, the media root. Each library's is there or in a folder inside, and its tracks'
paths start from that folder. `library.media_root_subpath` in `amusic.db` says which: `Classical/Opera`, or
`''` for the media root itself. It's `NULL` while the server doesn't know, and then nothing in the library
plays.

When a new library file turns up, the server looks for its first 100 tracks in the media root, and then in
each folder directly inside. The one with more than half of them is the library's. If there's none, or
several, an admin has to set it under Library Settings → General. A fork starts with the same folder.

`GET /api/v1/media/{library_id}/{track_id}/original` is a track's file. It needs no login, because
speakers can't log in: whoever knows the ids can get it. The name can end in any extension, such as
`original.m4a`, for players that go by that. Two other names convert it, with ffmpeg:

- `transcode.flac` loses nothing.
- `transcode.ogg` is Opus at 128 kbit/s.

The first request makes all of the file, even if it asks for a part. From the beginning, it gets the music as
it's made, and otherwise once it's done. The results are in `/data/app/cache/transcode`, up to
`media_server.cache_size`, and the ones used longest ago go first. The last one stays, even if
it's bigger than that by itself. That folder can be deleted while the
server is stopped, and needs no backup.

The database code uses [derepo](https://crates.io/crates/derepo), with plain SQL where a join is
better. Ids are derepo's, such as `usr_` and 26 characters, and sort by when they were made.

### Libraries

The files in `library/` are the list of libraries, and there's no other. The name of the file is the
library's id, and what people call it is inside. So a library can be backed up, moved to another server
or removed as a file, with the server stopped. If the server is running, an admin has to tell it to look
again, with `POST /api/v1/admin/library/refresh`. To copy one while the server is running, fork it: some of
its latest changes may still be in the `-wal` file beside it.

- **Fork** makes a new library that starts as a copy of another.
- **Replace with** puts a copy of another library in place of this one, which keeps its id and name. So
  you can try something in a fork, and then replace the original with it.
- **Delete** moves the file to `library/.trash/`, in a folder with the time. Replacing does the same with
  what was there before. To undo it, move what's in that folder back and refresh. Nothing empties the
  trash.

A fork keeps the ids of its works, recordings and so on, so an id means something only together
with its library's. In the API, everything in a library is under `/api/v1/library/{library_id}/`.

SQLite's `application_id` says that a file is ours: the letters `amu`, and then a byte for the version of
the format, which is 1. A file that isn't ours, is damaged, or is from a newer amusic is listed with that
problem, and the other libraries work as usual.

One library can be the favorite, which the web app opens first, for everyone. Its id is the setting
`library.favorite` in the `config` table of `amusic.db`.

## Logins

Every request to the API needs `Authorization: Bearer TOKEN`, except the few that log in or ask how the
server is. The token is one of these:

- **A session**, `am_ss_...`, from logging in. It ends 24 hours after its last use. The setting
  `session.expiry_ms` in the `config` table changes that.
- **An API key**, `am_sk_...`, for programs. Only admins can issue or revoke one. It never does more than
  its owner may, and stops working while they're disabled. A key without an owner is a service account.

Users and keys each have four permissions, for every library: `read`, `write`, `play`, and `admin`,
which includes the others and manages users, libraries, keys and settings.

A user is `invited` until they have a password, then `active`. A `disabled` user can't do anything, and
disabling one ends their sessions. There's always at least one active admin with a password: the server
refuses any change that would leave none.

An admin invites someone, or resets their password, by choosing a password or by making a link to
`/reset?code=...`. The server sends no email, so the admin passes the link on. It works once, for 48 hours
(`password_reset.expiry_ms`), and making another one cancels it.

After 10 wrong passwords or PINs for one user, the server refuses more, and then allows one every 6 seconds.

### The home screen

With the setting `auth.login_screen` at `home`, the login page shows everyone who can log in. Choose who you are, and type
your PIN. The first time, it asks for your password and a new PIN, which has from 4 to 12 digits. You can change it
under Profile. Anyone but an admin can choose to have no PIN, and then a click logs them in.
An admin turns the home screen on, and sets or removes people's PINs, under Server Settings → Users.

If you forget your PIN, log in with your email and password, and choose another under Profile. Any change to your
password deletes your PIN, and you choose one the next time. PINs do nothing while the setting is `credentials`.

**Only use it on a network that you trust.** Anyone who can reach the server sees everyone's names, and can log in as
those without a PIN. A PIN is much easier to guess than a password.

API keys and session tokens are in `amusic.db` as they are, not hashed, so keep that file private.
