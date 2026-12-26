use super::id;
use crate::context::Ctx;
use crate::db::{LibReadTxn, LibWriteTxn};
use crate::error::{Error, Result};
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
        inheritable: row.get("inheritable")?,
        notes: row.get("notes")?,
    })
}

/// Every tag, and how many works and recs have it, or a tag that implies it. With an attr, only
/// tags used with it, and only those uses.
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
                  WHERE substr(g.node_id, 1, 3) IN ('wrk', 'rec')
                    AND (?1 IS NULL OR g.attr = ?1)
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

/// Whether a tag can imply another. That can't lead back to where it began.
pub async fn validate_implies(
    tag: TagId,
    implies: TagId,
    txn: &LibReadTxn,
    _ctx: &Ctx,
) -> Result<()> {
    let params = (tag.to_string(), implies.to_string());
    let circular = txn.call(move |conn| {
        conn.query_row(
            "WITH RECURSIVE up(id) AS (
               SELECT ?2 UNION SELECT i.implies_id FROM up JOIN tag_implies i ON i.tag_id = up.id)
             SELECT EXISTS (SELECT 1 FROM up WHERE id = ?1)",
            params,
            |row| row.get(0),
        )
    });
    if circular.await? {
        return Err(Error::Invalid("A tag can't imply itself"));
    }
    Ok(())
}

/// Makes a tag imply a broader one.
pub async fn add_implies(
    tag: TagId,
    implies: TagId,
    txn: &LibWriteTxn<'_>,
    ctx: &Ctx,
) -> Result<()> {
    validate_implies(tag, implies, txn, ctx).await?;
    let sql = "INSERT INTO tag_implies (tag_id, implies_id) VALUES (?, ?)";
    let params = (tag.to_string(), implies.to_string());
    txn.call(move |conn| conn.execute(sql, params)).await?;
    Ok(())
}
