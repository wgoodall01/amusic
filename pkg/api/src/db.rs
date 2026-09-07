//! The catalog database: opening it, creating the schema, and helpers for hand-written SQL.
//!
//! Tables and their indexes come from the derepo models ([`schema_ddl`]). What derepo
//! cannot express, the `node_v` view, partial and expression indexes, and the span
//! triggers, is in [`EXTRA_DDL`]. Everything is `IF NOT EXISTS`, so
//! [`migrate`] is safe to run on every start.

use std::path::Path;

use derepo::sqlite::Connection;
use derepo::{DdlGenerator, Dialect};

use crate::model::{
    Attribute, Comp, Group, Handle, Link, Media, Person, Rec, Span, Tag, TagImplication, Tagging,
};

pub const CATALOG_FILE: &str = "catalog.sqlite3";

pub type DbError = derepo::sqlite::Error;

/// Schema that derepo's DDL generator cannot express.
pub const EXTRA_DDL: &str = r#"
-- Every thing: id, kind, name, description. For lookup by id and for cascades.
CREATE VIEW IF NOT EXISTS node_v AS
SELECT id, 'comp'   AS kind, name, description FROM comp   UNION ALL
SELECT id, 'rec'    AS kind, name, description FROM rec    UNION ALL
SELECT id, 'span'   AS kind, name, description FROM span   UNION ALL
SELECT id, 'media'  AS kind, name, description FROM media  UNION ALL
SELECT id, 'person' AS kind, name, description FROM person UNION ALL
SELECT id, 'group'  AS kind, name, description FROM grp    UNION ALL
SELECT id, 'tag'    AS kind, name, description FROM tag;

-- Siblings have distinct sort_orders.
CREATE UNIQUE INDEX IF NOT EXISTS comp_parent_sort ON comp(parent_id, sort_order) WHERE parent_id IS NOT NULL;

-- The same kind, ends and label are stored once.
CREATE UNIQUE INDEX IF NOT EXISTS link_unique ON link(kind, on_id, to_id, COALESCE(label, ''));

-- Span invariants. "prev"/"next" mean the rec's neighbouring spans in sort_order.
CREATE TRIGGER IF NOT EXISTS span_insert_check BEFORE INSERT ON span
BEGIN
  SELECT RAISE(ABORT, 'span: end_sample beyond media duration')
   WHERE NEW.end_sample IS NOT NULL
     AND NEW.end_sample > (SELECT duration_samples FROM media WHERE id = NEW.media_id);

  SELECT RAISE(ABORT, 'span: not contiguous with previous span on the same media')
   WHERE EXISTS (SELECT 1 FROM (SELECT media_id, end_sample FROM span WHERE rec_id = NEW.rec_id AND sort_order < NEW.sort_order ORDER BY sort_order DESC LIMIT 1) p
                  WHERE p.media_id = NEW.media_id AND p.end_sample IS NOT NEW.start_sample);

  SELECT RAISE(ABORT, 'span: not contiguous with next span on the same media')
   WHERE EXISTS (SELECT 1 FROM (SELECT media_id, start_sample FROM span WHERE rec_id = NEW.rec_id AND sort_order > NEW.sort_order ORDER BY sort_order LIMIT 1) n
                  WHERE n.media_id = NEW.media_id AND n.start_sample IS NOT NEW.end_sample);

  SELECT RAISE(ABORT, 'span: a rec''s spans on one media must be consecutive')
   WHERE EXISTS (SELECT 1 FROM span o WHERE o.rec_id = NEW.rec_id AND o.media_id = NEW.media_id)
     AND NEW.media_id IS NOT (SELECT media_id FROM span WHERE rec_id = NEW.rec_id AND sort_order < NEW.sort_order ORDER BY sort_order DESC LIMIT 1)
     AND NEW.media_id IS NOT (SELECT media_id FROM span WHERE rec_id = NEW.rec_id AND sort_order > NEW.sort_order ORDER BY sort_order LIMIT 1);

  SELECT RAISE(ABORT, 'span: overlaps a span of another rec on the same media')
   WHERE EXISTS (SELECT 1 FROM span o JOIN media m ON m.id = o.media_id
                  WHERE o.media_id = NEW.media_id AND o.rec_id <> NEW.rec_id
                    AND o.start_sample < COALESCE(NEW.end_sample, m.duration_samples, 9223372036854775807)
                    AND COALESCE(o.end_sample, m.duration_samples, 9223372036854775807) > NEW.start_sample);
END;

CREATE TRIGGER IF NOT EXISTS span_geometry_immutable BEFORE UPDATE OF rec_id, sort_order, media_id, start_sample, end_sample ON span
BEGIN
  SELECT RAISE(ABORT, 'span: geometry is immutable; replace the rec''s spans wholesale');
END;

CREATE TRIGGER IF NOT EXISTS span_delete_check BEFORE DELETE ON span
BEGIN
  SELECT RAISE(ABORT, 'span: deleting this span would open a gap; delete from the ends')
   WHERE OLD.media_id IS (SELECT media_id FROM span WHERE rec_id = OLD.rec_id AND sort_order < OLD.sort_order ORDER BY sort_order DESC LIMIT 1)
     AND OLD.media_id IS (SELECT media_id FROM span WHERE rec_id = OLD.rec_id AND sort_order > OLD.sort_order ORDER BY sort_order LIMIT 1);
END;
"#;

/// The complete schema: derepo-generated tables and indexes, then [`EXTRA_DDL`].
pub fn schema_ddl() -> String {
    let tables = DdlGenerator::new()
        .add::<Comp>()
        .add::<Rec>()
        .add::<Media>()
        .add::<Span>()
        .add::<Person>()
        .add::<Group>()
        .add::<Tag>()
        .add::<Handle>()
        .add::<Link>()
        .add::<Tagging>()
        .add::<TagImplication>()
        .add::<Attribute>()
        .generate(Dialect::Sqlite);
    format!("{tables}{EXTRA_DDL}")
}

/// Open (or create) the catalog file. WAL, foreign keys on, busy timeout.
pub async fn open(path: impl AsRef<Path>) -> Result<Connection, DbError> {
    Connection::open(path).await
}

/// A private in-memory catalog.
pub async fn open_in_memory() -> Result<Connection, DbError> {
    Connection::open_in_memory().await
}

/// Create anything missing from the schema. Idempotent.
pub async fn migrate(db: &Connection) -> Result<(), DbError> {
    let ddl = schema_ddl();
    db.call(move |conn| conn.execute_batch(&ddl))
        .await
        .map_err(DbError::Sqlite)
}

/// If `err` (or anything in its source chain) is a SQLite constraint violation, its message.
pub fn constraint_violation(err: &(dyn std::error::Error + 'static)) -> Option<String> {
    use derepo::sqlite::rusqlite;
    // derepo's wrappers are `#[error(transparent)]`, so the rusqlite error is not always its
    // own link in the source chain; look inside each wrapper too.
    fn as_rusqlite<'a>(e: &'a (dyn std::error::Error + 'static)) -> Option<&'a rusqlite::Error> {
        if let Some(e) = e.downcast_ref::<rusqlite::Error>() {
            return Some(e);
        }
        if let Some(derepo::sqlite::Error::Sqlite(e)) = e.downcast_ref::<derepo::sqlite::Error>() {
            return Some(e);
        }
        if let Some(derepo::DatabaseError::Sqlite(derepo::sqlite::Error::Sqlite(e))) =
            e.downcast_ref::<derepo::DatabaseError>()
        {
            return Some(e);
        }
        None
    }
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(e) = cur {
        if let Some(rusqlite::Error::SqliteFailure(ffi, msg)) = as_rusqlite(e)
            && ffi.code == rusqlite::ErrorCode::ConstraintViolation
        {
            return Some(msg.clone().unwrap_or_else(|| "constraint violation".into()));
        }
        cur = e.source();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schema_applies_twice() {
        let db = open_in_memory().await.unwrap();
        migrate(&db).await.unwrap();
        migrate(&db).await.unwrap();
        let tables: Vec<String> = db
            .call(|conn| {
                let mut s = conn.prepare("SELECT name FROM sqlite_master WHERE type IN ('table','view','trigger') ORDER BY name")?;
                let v = s.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
                Ok::<_, derepo::sqlite::rusqlite::Error>(v)
            })
            .await
            .unwrap();
        for t in [
            "comp",
            "rec",
            "span",
            "media",
            "person",
            "grp",
            "tag",
            "handle",
            "link",
            "tagging",
            "tag_implication",
            "attribute",
            "node_v",
            "span_insert_check",
        ] {
            assert!(tables.contains(&t.to_string()), "missing {t} in {tables:?}");
        }
    }

    #[tokio::test]
    async fn constraint_violations_are_recognised_through_derepo_wrappers() {
        use crate::model::{Tag, TagId};
        let db = open_in_memory().await.unwrap();
        migrate(&db).await.unwrap();
        let a = Tag {
            id: TagId::new(),
            name: "a".into(),
            category: "c".into(),
            description: None,
        };
        derepo::save(&a, &db).await.unwrap();
        let err = db
            .call(move |conn| {
                conn.execute("INSERT INTO handle(id, handle, node_id) VALUES ('hdl_1', 'x', 'tag_1'), ('hdl_2', 'x', 'tag_2')", [])?;
                Ok::<_, derepo::sqlite::rusqlite::Error>(())
            })
            .await
            .unwrap_err();
        assert!(constraint_violation(&err).unwrap().contains("UNIQUE"));
        let save_err = derepo::SaveError::Database(derepo::DatabaseError::Sqlite(
            derepo::sqlite::Error::Sqlite(err),
        ));
        assert!(constraint_violation(&save_err).is_some());
        assert!(constraint_violation(&derepo::QueryError::NotFound).is_none());
    }

    #[test]
    fn ddl_is_strict_and_text_keyed() {
        let ddl = schema_ddl();
        assert!(
            ddl.contains(
                "CREATE TABLE IF NOT EXISTS \"main\".\"comp\" (\n  \"id\" TEXT PRIMARY KEY"
            )
        );
        assert!(ddl.contains(") STRICT;"));
        assert!(ddl.contains("\"kind\" TEXT NOT NULL"));
    }
}
