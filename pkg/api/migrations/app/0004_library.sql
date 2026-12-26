-- What this server knows about each library, which isn't part of the library itself. The files in
-- library/ say which libraries there are: one gets a row here when it turns up.
CREATE TABLE library (
  id TEXT PRIMARY KEY CHECK (id GLOB 'lib_*'),
  -- Where its music is, inside the server's media root, such as 'Classical/Opera'. '' is the root itself.
  -- NULL while we don't know, and nothing plays until then.
  media_root_subpath TEXT CHECK (media_root_subpath NOT GLOB '/*' AND media_root_subpath NOT GLOB '*/')
) STRICT;
