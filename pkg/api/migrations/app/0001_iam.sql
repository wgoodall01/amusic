-- amusic.db: the app itself, not the music. Each library is a file of its own.
-- Times are UTC, as 2026-12-25 16:29:44.464588

CREATE TABLE user (
  id    TEXT PRIMARY KEY CHECK (id GLOB 'usr_*'),
  name  TEXT NOT NULL CHECK (name <> ''),
  email TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (email <> '')
) STRICT;

-- One way to log in. A user without a row can't use a password.
CREATE TABLE user_password (
  user_id     TEXT PRIMARY KEY REFERENCES user(id) ON DELETE CASCADE,
  bcrypt_hash TEXT NOT NULL,
  set_at      TEXT NOT NULL
) STRICT;

CREATE TABLE session (
  id         TEXT PRIMARY KEY CHECK (id GLOB 'ses_*'),
  token      TEXT NOT NULL UNIQUE CHECK (token GLOB 'am_ss_*'),
  user_id    TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL                -- moves forward whenever the session is used
) STRICT;
CREATE INDEX session_user ON session(user_id);
CREATE INDEX session_expires ON session(expires_at);

CREATE TABLE api_key (
  id      TEXT PRIMARY KEY CHECK (id GLOB 'api_*'),
  api_key TEXT NOT NULL UNIQUE CHECK (api_key GLOB 'am_sk_*'),  -- not hashed: signing a URL needs it
  name    TEXT NOT NULL CHECK (name <> ''),
  owner   TEXT REFERENCES user(id) ON DELETE CASCADE            -- NULL for a service account
) STRICT;
CREATE INDEX api_key_owner ON api_key(owner);

-- What a user or an API key may do, in every library. Each has exactly one row.
CREATE TABLE permission (
  principal TEXT PRIMARY KEY CHECK (principal GLOB 'usr_*' OR principal GLOB 'api_*'),
  admin     INTEGER NOT NULL CHECK (admin IN (0, 1)),           -- implies all the others
  read      INTEGER NOT NULL CHECK (read IN (0, 1)),
  write     INTEGER NOT NULL CHECK (write IN (0, 1)),
  play      INTEGER NOT NULL CHECK (play IN (0, 1))
) STRICT;

-- principal can't be a foreign key, so these clean up. They run for cascades too.
CREATE TRIGGER user_permission AFTER DELETE ON user
BEGIN DELETE FROM permission WHERE principal = OLD.id; END;
CREATE TRIGGER api_key_permission AFTER DELETE ON api_key
BEGIN DELETE FROM permission WHERE principal = OLD.id; END;

-- Settings, with names like session.expiry_ms. One that isn't here has its default.
CREATE TABLE config (
  id    TEXT PRIMARY KEY CHECK (id <> ''),
  value BLOB NOT NULL CHECK (json_valid(value, 8))              -- JSONB: insert with jsonb(?)
) STRICT;
