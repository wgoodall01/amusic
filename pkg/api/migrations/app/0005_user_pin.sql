-- What someone types to log in as themselves on the home screen, if auth.login_screen is home. A user
-- without a row has yet to choose. Whatever changes their password deletes it.
CREATE TABLE user_pin (
  user_id     TEXT PRIMARY KEY REFERENCES user(id) ON DELETE CASCADE,
  bcrypt_hash TEXT,
  length      INTEGER NOT NULL,           -- 0 if they chose to have no PIN, so that a click logs them in
  CHECK ((bcrypt_hash IS NULL AND length = 0) OR (bcrypt_hash IS NOT NULL AND length BETWEEN 4 AND 12))
) STRICT;
