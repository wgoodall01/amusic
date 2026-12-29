# pkg/api

The API server: Rust, axum, and SQLite through [derepo](https://docs.rs/derepo). It serves everything
under `/api`, and generates the OpenAPI spec that the web app's client is made from.

## Layout

| In `src` | |
|---|---|
| `api/` | HTTP handlers. Take the request apart, call one service, return the result. |
| `service/` | What the app does: rules, permission checks and transactions, by kind of thing. |
| `repo/` | All the SQL, by table. `validate` keeps what a table holds sensible, before every create and update. |
| `args.rs` | `Args`: the command line, for only what the server needs before it can read settings. There are no environment variables. |
| `attempts.rs` | `Attempts`: how many wrong passwords and PINs a user can have in a minute. |
| `config.rs` | Every setting in the `config` table: its id, name, type and default. |
| `app.rs` | `App`, which lasts as long as the server: command line, settings and databases. |
| `context.rs` | `Ctx`, which lasts as long as a request: who is asking, and what they may do. |
| `libraries.rs` | `Libraries`: the library files. The only code that adds, moves or removes one. |
| `media_file.rs` | Finding a music file on the disk, however its name is spelled there. |
| `transcode.rs`, `ffmpeg.rs` | Converting music with the `ffmpeg` program, and what an admin sees about it. |
| `player.rs` | The `PlayerProtocol` trait, what a player can say and do, and `Players`, the ones found. |
| `sonos/` | Sonos speakers, as a `PlayerProtocol`. `fake.rs` has pretend ones, for tests. |
| `watch_lock.rs` | A lock that tells those who watch it when what's inside changed, and versions to find out what. |
| `log/` | `LogBuffer`: the newest lines of the log, for admins, and `files.rs`, which writes them all to the disk. |
| `model.rs` | A struct for each table, and the ids. |
| `error.rs` | `Error`, which services and repos return. `api/error.rs` turns it into a status code. |
| `attr.rs` | The built-in attributes, and how attributes show and sort. |
| `text.rs` | How people search and sort: without accents, and with No. 2 before No. 10. |
| `db.rs`, `page.rs`, `password.rs`, ... | Plumbing. |
| `bin/` | `server`, `gen_openapi_spec`, and `container_init`, which is PID 1 in the container. |

`migrations/app` has the schema of `amusic.db`, and `migrations/library` that of a library.

## Services and repos

- Calls go one way: `api` → `service` → `repo`. Handlers never use a repo, only repos contain SQL, and
  only `api` knows about HTTP. Services may call each other.
- Each table has one service that writes to it. Other services go through that one.
- A public service function is a whole operation: it checks permissions, begins its own transaction, and
  commits with every invariant intact. One that is only a step of something bigger takes a transaction
  instead, and is `pub(super)`: `&AppReadTxn` if it only reads, otherwise `&AppWriteTxn<'_>`.
- **`ctx: &Ctx` is the last argument of every service and repo function**, named `_ctx` if it's unused.
  The only way to get a `Ctx` is to authenticate, so these can't be called without a login.
- **A function without a `Ctx` is Weird:** it runs before anybody has logged in. Start its doc comment
  with "Weird:" and why, keep it small, and assume that a stranger is calling it. Avoid adding more.
- Check permissions with `ctx.require_permission(&[Permission::Write]).await?`. Use `has_permission` to
  choose between two behaviors.

## Transactions

- `let txn = ctx.read_app().await?` reads `amusic.db`. There can be any number at once, and they don't
  wait for anyone.
- `let (txn, ctx) = ctx.write_app().await?` writes to it, one at a time: the others wait. Dropping it
  undoes it, so finish with `txn.commit().await?`. It works wherever a read transaction does.
- `ctx.read_library(id)` and `ctx.write_library(id)` do the same in a library, and give a `LibReadTxn` or
  a `LibWriteTxn`. The types keep the two databases apart. There's no writing to both at once, so nothing
  in `amusic.db` may depend on what's in a library.
- Know which one you need at the start. SQLite can't reliably turn a read into a write: if anybody else
  has written meanwhile, it fails.
- **A service function that only reads takes `&Ctx`, and one that writes takes `&mut Ctx`.** A write holds
  on to the `Ctx`, and gives you a `&Ctx` to use until it's done. So a write inside a write doesn't
  compile, and neither does calling another service's public function that writes. Call its `pub(super)`
  step, with your transaction.
- A read inside a write works, but doesn't see what the write has changed. Read with the write's `txn`.
- **Weird functions have no `Ctx`, so nothing stops them from nesting writes.** They use
  `app.weird_read_app()` and `app.weird_write_app()`. Never begin a write there while holding another: it
  waits five seconds, and fails. Never use these two where there's a `Ctx`.
- Don't do anything slow in a write, such as hashing a password or reading a file.

## Database

- Table names are singular, always. Tables are `STRICT`, with constraints for whatever SQLite can check in
  a row. There are no triggers.
- A rule that a constraint can't hold belongs in the table's repo, in a `validate` that every create and update
  there calls. So nobody else can store something that breaks it.
- `tagging.node_id` has no foreign key, since it can be of any kind. Whatever deletes a work, recording
  or tag must delete what's said about it and about all that's in it, with `tagging::delete_with` or the like.
- Ids are derepo's, with a tag for the kind of thing: `usr_...`, `api_...`.
- Use derepo for simple reads and writes, and plain SQL through `txn.call` when a join is better.
- To change a schema, add a file to its folder in `migrations/` and to the list in `db.rs`. Never edit one that has
  been released.
- The files in `library/` are the list of libraries. The `library` table in `amusic.db` only has what this
  server knows about each, which is where its music is. If anything else there refers
  to one, by id, that library may be gone.
- An id in a library is only unique there: a fork has the same ones. Always pair it with the library's.
- Read a setting with `app.setting::<SessionExpiry>(&txn)`. An invalid value in the table counts as absent, so
  it gives the default. To add a setting, implement `Setting` in `config.rs`, list it in `SETTINGS`, and add it to
  the table in the README.
- What's said about something is a tagging, of an attribute by its slug, or of a plain tag. The built-in
  attributes are in `attr.rs`, and a library's own are in its `attr` table, with a slug that begins with `_`.
  Only build one in if code depends on it. Ids elsewhere are all `eid_*`, such as `eid_mb_work`.
- An asset's path is in Unicode NFC, from its library's music folder. The disk may spell it another way, so only
  open one with `media_file::find`, which also keeps it in
  the media root. `ServerLibrary::path_from_root` puts the library's folder before the asset's path.
- A slug, and the kind of value, never change. The API returns values as they are, and the web app formats them
  with `GET /library/{library_id}/config`. Only search uses `display_format` here.
- `admin` implies the other permissions, and a constraint makes sure. So only check for `admin`.
- After a change that could take away the last admin who can log in, check
  `permission::any_admin_can_log_in` before you commit.
- Check a password or a PIN only inside `app.attempts.limit`, which refuses after 10 wrong ones in a minute.
- A user's PIN is only good while their password is the same: whatever changes that deletes the PIN. An admin can't
  choose to have none. PINs only work while `auth.login_screen` is `home`.
- Don't log or return a password, a PIN, a session token or an API key. An API key is shown once, on creation.

## Endpoints

- **Names are in `snake_case`, everywhere in the API**: paths, parameters, JSON fields and enum values. It's
  `/api_key` and `/password_reset`, never `/api-key`. A test checks this.
- Resources are singular: `GET /{resource}/search`, `POST /{resource}`, and `GET`,
  `PATCH` and `DELETE /{resource}/{id}`. In a `PATCH`, what's absent stays the same.
- What's in a library is under `/library/{library_id}/`.
- **What only admins may do is under `/admin/`**, where `guard_admin` turns everyone else away. The service
  checks the permission too.
- **What people do to their own account is under `/me`, and never takes a user's id.** It's for whoever the
  `Ctx` says. Don't make one endpoint do both: add one to each, on top of the same `pub(super)` step.
- Lists have pages with a cursor, never an offset. Use `PageRef` and `Paged`. They're newest first, but
  what's in a library is in alphabetical order, through `PageRef::sorted` and `text::sort_key`.
- `getWork` has all the parts, at any depth, and all the performances with their tracks, without pages. No
  work has more than a few hundred. `getRec` has everything in a recording in the same way.
- A **track** is a `rec` with an asset, which is its file. A **performance** of a work is all the tracks with the
  same parent that play some of it. It isn't stored: `service/rec.rs` works it out, and `repo::rec::build_queue`
  does in SQL, for thousands of works at once.
- What's said of an album holds for its tracks if the attribute, or the plain tag, is `inheritable`. That's never
  stored either. `Recs::said` has it, and answers keep it apart in `inherited`.
- `/related`, of a work or a recording, is what its menu leads to. `service/related.rs` decides what counts.
- What refers to a work has its whole `path`, so that nobody has to ask for its parents.
- `Works::all` reads every work, which only a text search needs. Otherwise use `Works::some`.
- A field that says which variant something is, is called `kind`, not `type`.
- Take `Ctx` as the first argument of a handler, so that a stranger learns nothing but "log in". A public
  endpoint has no `Ctx` and says `security(())`. A test fails if the two don't agree.
- Every operation has a unique `operation_id`: its path without the parameters, then a verb if the path doesn't
  end in one, such as `admin_user_search` and `library_work_get`. That way a sorted list keeps related ones
  together. The web client's functions get their names from it, in camel case (`adminUserSearch`). A test checks this.
- Take arguments with `Body`, `Params` and `PathId`, not axum's own, so that all errors look the same.
- List new handlers in `api::router`, and run `make codegen`.

## Players

- A player keeps its own queue, and other apps change it. So nothing about it is in our databases.
- Each protocol has a `monitor`, the only thing that reads from players. It finds them, and reports what
  they do as `Event`s. How it finds out is up to it. `Players` runs the monitors, begins them again when they
  fail, and keeps the last of what they said in memory, in `player/list.rs`. Services read that.
- An admin can turn a protocol off, with the setting `media_player.{protocol_id}.enabled`. `Players` asks
  `PlayerProtocol::enabled` whenever a monitor would begin. If it's off, it has no players until a restart.
- Sonos speakers tell us what they do over a WebSocket. Each speaker's task (`sonos/speaker.rs`) owns the one to it, so
  when the task ends, that closes. A sleeping speaker doesn't hang up, and would believe afterwards that we still know
  everything, so its task has to.
- Every Sonos speaker says who else there is, whenever that changes. Its task then asks it once who's asleep, and sends
  both to the others on a bus, as a `Directory`. There's no main speaker, and the lists aren't merged into one truth:
  - A task ends at once when another speaker says that its own is asleep.
  - If another speaker leaves it out, it only checks: a heartbeat, then a new connection. If that fails too, it ends.
  - `sonos/monitor.rs` begins a task for whoever is mentioned, and again for one that went offline, for as long as
    somebody mentions it.
  - Who leads a speaker is what the speaker itself says.
- There's a heartbeat every minute, since a speaker without power says nothing. Otherwise, don't poll them, and don't use UPnP subscriptions: those outlive a server that didn't end them. SOAP is only for
  what the socket can't do: queues and groups.
- Go easy on a speaker's queue. A speaker once stopped answering anyone after several long reads in a row, and
  came back with nothing in its queue. So the monitor only reads a queue when `queueVersion` isn't the one it has,
  once that stops changing, one speaker at a time, with a breath between pages and a rest of 5 seconds after. If
  that fails, it waits longer each time. Meanwhile `Status::queue` says that what we have is old.
- Every connection closes when the monitor ends, however it ends. `Sonos::awake` is only there while it runs, so
  no command gets out after that, not even the rest of a long queue.
- A command changes a player and returns. It doesn't change what's in memory: the monitor sees what came of it.
- `GET /player/watch` tells the web app what's different, as server-sent events, through `api/watch.rs`. The
  `PlayerList` is in a `WatchLock`, which wakes the watchers after a change, and each player in it is
  `Versioned`. A `WatchCursor` knows the versions that a watcher was told, and finds what changed since.
- A version covers all that's inside. So the queues have versions of their own, next to the players and not in
  them. A queue can be long, and most of what a player says has nothing to do with it.
- A player's `playback_state` is `Follower`, with the id of its leader, or `Leader`, also if it's alone. Only a
  leader has a queue, says what's playing, and takes commands. Refuse one to a follower, and never pass it on:
  music must not start in a room that nobody chose.
- Whatever would run on by itself has to end when `App::shutdown` is cancelled, within `app::GRACE`.
- Check everything that will be played before touching the player. A replaced queue can't be brought back.
- A portable player sleeps when it's left alone. Then `requires_wake` is true: whatever it says about itself may be
  old, and `Players::of` refuses every command until `Players::wake` has woken it. That returns once the monitor sees
  it awake. A sleeping Sonos speaker answers nothing, but the others know that it's asleep. With no other speaker on, nobody
  knows of it.
- `PlayerIcon` has a few kinds that suit any brand. Each protocol picks from those.
- Only `sonos/` knows about Sonos. Another protocol implements `PlayerProtocol`.
- A `PlayerId` is the protocol's id, a `_`, and an id that only the protocol understands. Each player says whether
  it's `groupable`, and `Players::join` refuses two that can't be together.
- `App::run` follows the players, not `App::new`, so tests never touch the network.
- **Never play on a real speaker, or change one, without asking the person whose it is.** Other people live with
  them.

## Logging

- Log with `tracing`: a plain sentence, and what it's about in fields. The page for admins, its download and
  the files all have the same lines, as a `LogLine`. Never put a password, a token or an API key in a field. Addresses
  are logged as they are, even with the code of a reset link: whoever can read the log can make one.
- The levels:
  - `fatal!` is for what should never happen, and is worth an email to whoever looks after the server: it can't start,
    or the code panicked. It's ours: `tracing` only has a field for it.
  - `error!` and `warn!` are for real problems, which somebody should look into. Not for a bad request.
  - `info!` is for a person to watch. A change, a transcode, or what a speaker does.
  - `debug!` has what helps to find out why something is slow or wrong. It's in the log's files and in the app, so not
    for every row or packet.
  - `trace!` can have anything, and is only ever printed. It's free while it's off, so leave it in.
- Every request has a span, `request`, whose fields are in `http_server.rs`: `client_ip`, the `url` as they know it, the
  `route` with its `{}`, `range` and `content_range`, and later who asks (`user_id` or `api_key_id`). Set the ones that
  are empty at first with `log::note`. If the library is only in the body, call `log_library`.
- A request says "started" at `debug`, then "finished" at `info` with its status, its `latency_ms`, and the `error` it
  returned, then how much was sent at `debug`. Those that read the log aren't logged, or there'd always be more to read.
- For music, the span also has the `track_id`, the `format`, and `transcode_cache`: `hit`, `miss`, or `in_progress` if
  somebody else had just asked for the same. `transcode_waited_ms` is how long it waited for a whole file. "transcoded"
  says how long ffmpeg took, how long it waited for its turn, and how full the cache is.
- "started" comes from the span itself. `STARTS`, in `log/mod.rs`, has the names of the spans that do that.
- Each protocol's monitor runs in a span, `media_player`, which there's only while it's enabled, and each speaker has a
  task of its own inside, in a span with its name, address and serial number. A command to a speaker is in that same
  kind of span, inside its request. So whatever changed a speaker without a line that says who asked came from another
  app.
- `tokio::spawn` leaves the span behind. Use `.in_current_span()`.
- A line's component comes from its request's route, or else from the module: see `LogComponent::of`.
- `Client::of` finds out who asks, once, in `http_server.rs`. Behind proxies, it's the last address that isn't on our own
  network, since whoever asks can put anything before that.
- `GET /admin/log/watch` only says how far the log goes. Whoever follows it asks for everything after the last line
  they have, so nothing is lost with the connection.
- `info` and above is printed. The page and the files get our own `debug` lines too. `RUST_LOG` changes both, but
  `trace` is only ever printed. In tests, `LogBuffer::test_listen` gets what a thread logs.

## Build and test

```sh
make build-api     # build
make dev-api       # run, on http://localhost:8000, with docs at /api/docs. Restarts after a change
make test          # all tests, in a few seconds
cargo test NAME    # some of them
make lint-api      # rustfmt and clippy, where a warning is an error
```

- `src/api/tests.rs` tests through HTTP. Use it for what a client can see.
- `src/service/tests.rs` calls services. `App::test()` has a new database, `Ctx::test(&app)` is an admin,
  and `Ctx::test_as` is anyone else.
- Tests use a real SQLite file. Don't mock the database.
