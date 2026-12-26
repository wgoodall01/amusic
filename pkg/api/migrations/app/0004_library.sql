-- What this server knows about each library, which isn't part of the library itself. The files in
-- library/ say which libraries there are: one gets a row here when it turns up.
CREATE TABLE library (
  id        TEXT PRIMARY KEY CHECK (id GLOB 'lib_*'),
  media_dir TEXT CHECK (media_dir GLOB '/*')  -- where its music is, on this server. NULL while we don't
                                              -- know, and nothing plays until then
) STRICT;
