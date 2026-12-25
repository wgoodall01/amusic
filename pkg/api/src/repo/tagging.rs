//! What has which tags and values. A node is anything that can be tagged, by its id.

use super::{json_ids, tag};
use crate::context::Ctx;
use crate::db::LibReadTxn;
use crate::error::Result;
use crate::model::{TagId, Tagging};
use derepo::sqlite::rusqlite::{Params, Statement};
use std::collections::HashMap;
use std::fmt::Display;
use std::hash::Hash;
use std::str::FromStr;

/// In the order of the attrs, by node.
pub type Taggings<I> = HashMap<I, Vec<Tagging>>;

/// Everything said about these nodes.
pub async fn of<I: NodeId>(nodes: &[I], txn: &LibReadTxn, _ctx: &Ctx) -> Result<Taggings<I>> {
    let nodes = json_ids(nodes);
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(&select(
            "json_each(?) n CROSS JOIN tagging g ON g.node_id = n.value",
            "",
        ))?;
        collect(&mut query, [nodes])
    });
    Ok(found.await?)
}

/// Everything said about all nodes of a kind: `cmp`, `rec`.
pub async fn of_all<I: NodeId>(
    kind: &'static str,
    txn: &LibReadTxn,
    _ctx: &Ctx,
) -> Result<Taggings<I>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(&select(
            "tagging g",
            "WHERE g.node_id BETWEEN ?1 || '_' AND ?1 || '_~'",
        ))?;
        collect(&mut query, [kind])
    });
    Ok(found.await?)
}

pub trait NodeId: FromStr<Err: Display> + Display + Eq + Hash + Send + 'static {}
impl<I: FromStr<Err: Display> + Display + Eq + Hash + Send + 'static> NodeId for I {}

fn select(from: &str, only: &str) -> String {
    format!(
        "SELECT g.node_id, a.name AS attr, CAST(g.value AS TEXT) AS value, g.note, t.*
         FROM {from} LEFT JOIN attr a ON a.id = g.attr_id LEFT JOIN tag t ON t.id = g.tag_id
         {only} ORDER BY a.rowid NULLS LAST, g.rowid"
    )
}

fn collect<I: NodeId>(query: &mut Statement, params: impl Params) -> anyhow::Result<Taggings<I>> {
    let mut rows = query.query(params)?;
    let mut all = Taggings::new();
    while let Some(row) = rows.next()? {
        let node: String = row.get("node_id")?;
        let node = node.parse().map_err(|e| anyhow::anyhow!("{node}: {e}"))?;
        let tagged = row.get::<_, Option<String>>("id")?.is_some();
        all.entry(node).or_default().push(Tagging {
            attr: row.get("attr")?,
            tag: tagged.then(|| tag::from_row(row)).transpose()?,
            value: row.get("value")?,
            note: row.get("note")?,
        });
    }
    Ok(all)
}

/// A tag, or any that implies it.
const TAG_AND_NARROWER: &str = "WITH RECURSIVE t(id) AS (
    SELECT ?1 UNION SELECT i.tag_id FROM t CROSS JOIN tag_implies i ON i.implies_id = t.id)";

/// The nodes of a kind that have a tag, or one that implies it, with this attr. An empty attr is for
/// tags without one.
pub async fn nodes<I: NodeId>(
    kind: &'static str,
    tag: TagId,
    attr: Option<String>,
    txn: &LibReadTxn,
    _ctx: &Ctx,
) -> Result<Vec<I>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(&format!(
            "{TAG_AND_NARROWER}
             SELECT DISTINCT g.node_id FROM t CROSS JOIN tagging g ON g.tag_id = t.id
             LEFT JOIN attr a ON a.id = g.attr_id
             WHERE g.node_id BETWEEN ?2 || '_' AND ?2 || '_~'
               AND (?3 IS NULL OR coalesce(a.name, '') = ?3)"
        ))?;
        let found = query.query_and_then((tag.to_string(), kind, attr), |row| {
            let node: String = row.get(0)?;
            node.parse().map_err(|e| anyhow::anyhow!("{node}: {e}"))
        })?;
        found.collect()
    });
    Ok(found.await?)
}

/// How many nodes of each kind have a tag, or one that implies it, by attr.
pub async fn count(
    tag: TagId,
    txn: &LibReadTxn,
    _ctx: &Ctx,
) -> Result<Vec<(String, Option<String>, i64)>> {
    let found = txn.call(move |conn| {
        let mut query = conn.prepare_cached(&format!(
            "{TAG_AND_NARROWER}
             SELECT substr(g.node_id, 1, 3), a.name, count(DISTINCT g.node_id)
             FROM t CROSS JOIN tagging g ON g.tag_id = t.id LEFT JOIN attr a ON a.id = g.attr_id
             GROUP BY 1, 2 ORDER BY 1, a.rowid NULLS LAST"
        ))?;
        let found = query.query_and_then([tag.to_string()], |row| {
            anyhow::Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        found.collect()
    });
    Ok(found.await?)
}
