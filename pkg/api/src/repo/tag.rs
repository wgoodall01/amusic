use super::id;
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{Tag, TagId};
use derepo::Model;
use derepo::sqlite::rusqlite::Row;

pub async fn get(id: TagId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Option<Tag>> {
    Ok(Tag::try_get(id, txn).await?)
}

pub(super) fn from_row(row: &Row) -> anyhow::Result<Tag> {
    Ok(Tag {
        id: id(row, "id")?,
        kind: row.get("kind")?,
        name: row.get("name")?,
        sort_name: row.get("sort_name")?,
        notes: row.get("notes")?,
    })
}

/// Every tag, and how many comps, recs and releases have it, or a tag that implies it. With an attr, only tags
/// used with it, and only those uses.
pub async fn uses(attr: Option<String>, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<(Tag, i64)>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(
            "WITH RECURSIVE
               narrower(id, tag_id) AS (
                 SELECT id, id FROM tag
                 UNION SELECT n.id, i.tag_id FROM narrower n JOIN tag_implies i ON i.implies_id = n.tag_id),
               used(id, uses) AS (
                 SELECT n.id, count(DISTINCT g.node_id)
                   FROM narrower n CROSS JOIN tagging g ON g.tag_id = n.tag_id
                  WHERE substr(g.node_id, 1, 3) IN ('cmp', 'rec', 'rel')
                    AND (?1 IS NULL OR g.attr_id = (SELECT id FROM attr WHERE name = ?1))
                  GROUP BY n.id)
             SELECT t.*, coalesce(u.uses, 0) AS uses FROM tag t LEFT JOIN used u ON u.id = t.id
              WHERE ?1 IS NULL OR u.uses > 0",
        )?;
        let found =
            query.query_and_then([attr], |row| anyhow::Ok((from_row(row)?, row.get("uses")?)))?;
        found.collect()
    });
    Ok(found.await?)
}

/// What a tag implies, directly.
pub async fn implied_by(tag: TagId, txn: &LibReadTxn, ctx: &Ctx) -> Result<Vec<Tag>> {
    let sql = "SELECT t.* FROM tag_implies i JOIN tag t ON t.id = i.implies_id
               WHERE i.tag_id = ?";
    related(sql, tag, txn, ctx).await
}

/// The tags that imply this one, directly.
pub async fn implying(tag: TagId, txn: &LibReadTxn, ctx: &Ctx) -> Result<Vec<Tag>> {
    let sql = "SELECT t.* FROM tag_implies i JOIN tag t ON t.id = i.tag_id
               WHERE i.implies_id = ?";
    related(sql, tag, txn, ctx).await
}

async fn related(sql: &'static str, tag: TagId, txn: &LibReadTxn, _ctx: &Ctx) -> Result<Vec<Tag>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(sql)?;
        query.query_and_then([tag.to_string()], from_row)?.collect()
    });
    Ok(found.await?)
}
