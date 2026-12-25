-- Invitations, resetting passwords, disabling users, and what a session was last used from.

-- An invited user has yet to choose a password. A disabled one can't do anything.
ALTER TABLE user ADD COLUMN state TEXT NOT NULL DEFAULT 'active'
  CHECK (state IN ('invited', 'active', 'disabled'));

-- A link for choosing a password without knowing the old one. A user has one at most, so a new link
-- replaces the last. Using it deletes it.
CREATE TABLE password_reset (
  user_id    TEXT PRIMARY KEY REFERENCES user(id) ON DELETE CASCADE,
  kind       TEXT NOT NULL CHECK (kind IN ('invite', 'reset')),  -- only changes how it looks
  token      TEXT NOT NULL UNIQUE CHECK (length(token) = 40),
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL
) STRICT;

CREATE TABLE new_session (
  id           TEXT PRIMARY KEY CHECK (id GLOB 'ses_*'),
  token        TEXT NOT NULL UNIQUE CHECK (token GLOB 'am_ss_*'),
  user_id      TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  created_at   TEXT NOT NULL,
  last_used_at TEXT NOT NULL,             -- to the minute
  expires_at   TEXT NOT NULL,             -- moves forward whenever the session is used
  ip           TEXT,                      -- these two are from its last use
  user_agent   TEXT
) STRICT;
INSERT INTO new_session (id, token, user_id, created_at, last_used_at, expires_at)
  SELECT id, token, user_id, created_at, created_at, expires_at FROM session;
DROP TABLE session;
ALTER TABLE new_session RENAME TO session;
CREATE INDEX session_user ON session(user_id);
CREATE INDEX session_expires ON session(expires_at);

-- Admin implies the rest, and now a row has to say so.
DROP TRIGGER user_permission;
DROP TRIGGER api_key_permission;
CREATE TABLE new_permission (
  principal TEXT PRIMARY KEY CHECK (principal GLOB 'usr_*' OR principal GLOB 'api_*'),
  admin     INTEGER NOT NULL CHECK (admin IN (0, 1)),
  read      INTEGER NOT NULL CHECK (read IN (0, 1)),
  write     INTEGER NOT NULL CHECK (write IN (0, 1)),
  play      INTEGER NOT NULL CHECK (play IN (0, 1)),
  CHECK (NOT admin OR (read AND write AND play))
) STRICT;
INSERT INTO new_permission
  SELECT principal, admin, read OR admin, write OR admin, play OR admin FROM permission;
DROP TABLE permission;
ALTER TABLE new_permission RENAME TO permission;
CREATE TRIGGER user_permission AFTER DELETE ON user
BEGIN DELETE FROM permission WHERE principal = OLD.id; END;
CREATE TRIGGER api_key_permission AFTER DELETE ON api_key
BEGIN DELETE FROM permission WHERE principal = OLD.id; END;
