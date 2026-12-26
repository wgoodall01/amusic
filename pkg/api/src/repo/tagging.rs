//! What has which tags and values. A node is anything that can be tagged, by its id.

use super::{attr, json_ids, tag};
use crate::attr::{AttrKind, NodeKind};
use crate::context::Ctx;
use crate::db::{LibReadTxn, LibWriteTxn};
use crate::error::{Error, Result};
use crate::model::{TagId, Tagging};
use chrono::NaiveDate;
use derepo::sqlite::rusqlite::types::Value;
use derepo::sqlite::rusqlite::{Params, Statement};
use std::collections::HashMap;
use std::fmt::Display;
use std::hash::Hash;
use std::str::FromStr;

/// By node, in the order they were said.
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
        "SELECT g.node_id, g.attr, CAST(g.value AS TEXT) AS value, g.note, t.*
         FROM {from} LEFT JOIN tag t ON t.id = g.tag_id
         {only} ORDER BY g.rowid"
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
             WHERE g.node_id BETWEEN ?2 || '_' AND ?2 || '_~'
               AND (?3 IS NULL OR coalesce(g.attr, '') = ?3)"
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
             SELECT substr(g.node_id, 1, 3), g.attr, count(DISTINCT g.node_id)
             FROM t CROSS JOIN tagging g ON g.tag_id = t.id GROUP BY 1, 2 ORDER BY 1"
        ))?;
        let found = query.query_and_then([tag.to_string()], |row| {
            anyhow::Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        found.collect()
    });
    Ok(found.await?)
}

/// How much has been said with an attr.
pub async fn count_with(attr: &str, txn: &LibReadTxn, _ctx: &Ctx) -> Result<i64> {
    let attr = attr.to_string();
    let sql = "SELECT count(*) FROM tagging WHERE attr = ?";
    let count = txn.call(move |conn| conn.query_row(sql, [attr], |row| row.get(0)));
    Ok(count.await?)
}

/// Something to say about a node, with either a tag or a value.
#[derive(Debug, Clone)]
pub struct NewTagging {
    pub node_id: String,
    pub attr: Option<String>,
    pub tag_id: Option<TagId>,
    pub value: Option<Value>,
    pub note: Option<String>,
}

/// The tags at hand, and all that they imply.
const UP: &str = "SELECT i.implies_id FROM up JOIN tag_implies i ON i.tag_id = up.id";

/// Whether the attr allows it, and it isn't said already.
pub async fn validate(new: &NewTagging, txn: &LibReadTxn, ctx: &Ctx) -> Result<()> {
    let invalid = |why| Err(Error::Invalid(why));
    if new.tag_id.is_some() == new.value.is_some() {
        return invalid("Say either a tag or a value");
    }
    let tag = match new.tag_id {
        Some(id) => {
            let tag = tag::get(id, txn, ctx).await?;
            Some(tag.ok_or(Error::NotFound("tag"))?)
        }
        None => None,
    };

    let mut single = false;
    if let Some(slug) = &new.attr {
        let attrs = attr::all(txn, ctx).await?;
        let attr = attrs.get(slug).ok_or(Error::NotFound("attribute"))?;
        single = attr.single;
        let on = |on: &NodeKind| {
            new.node_id
                .split('_')
                .next()
                .is_some_and(|kind| kind == on.prefix())
        };
        if !attr.applies_to.iter().any(on) {
            return invalid("That attribute doesn't apply to this");
        }
        let fits = match (attr.kind, &new.value) {
            (AttrKind::Tag, None) => true,
            (AttrKind::Text, Some(Value::Text(_))) => true,
            (AttrKind::Number, Some(Value::Integer(_) | Value::Real(_))) => true,
            (AttrKind::Date, Some(Value::Text(date))) => is_date(date),
            _ => false,
        };
        if !fits {
            return invalid("That attribute takes another kind of value");
        }
        if let (Some(kinds), Some(tag)) = (&attr.tag_kinds, &tag)
            && !tag.kind.as_ref().is_some_and(|kind| kinds.contains(kind))
        {
            return invalid("That attribute doesn't take this kind of tag");
        }
    } else if tag.is_none() {
        return invalid("A value needs an attribute");
    }

    let params = (
        new.node_id.clone(),
        new.attr.clone(),
        new.tag_id.map(|id| id.to_string()),
        new.value.clone(),
    );
    let found = txn.call(move |conn| {
        conn.query_row(
            &format!(
                "WITH RECURSIVE up(id) AS (
                   SELECT tag_id FROM tagging WHERE node_id = ?1 AND attr IS ?2 UNION {UP})
                 SELECT EXISTS (SELECT 1 FROM comp WHERE id = ?1 UNION ALL
                                SELECT 1 FROM rec WHERE id = ?1 UNION ALL
                                SELECT 1 FROM track WHERE id = ?1 UNION ALL
                                SELECT 1 FROM release WHERE id = ?1 UNION ALL
                                SELECT 1 FROM tag WHERE id = ?1),
                        EXISTS (SELECT 1 FROM tagging WHERE node_id = ?1 AND attr IS ?2),
                        EXISTS (SELECT 1 FROM up WHERE id = ?3) OR
                        EXISTS (SELECT 1 FROM tagging WHERE node_id = ?1 AND attr IS ?2 AND value = ?4)"
            ),
            params,
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
    });
    let (exists, has_one, said): (bool, bool, bool) = found.await?;
    if !exists {
        return invalid("There's nothing with that id to say it about");
    }
    if said {
        return invalid("That's already said, or implied by another tag");
    }
    if single && has_one {
        return invalid("That attribute takes a single value");
    }
    Ok(())
}

/// 1970, 1970-03 or 1970-03-26.
fn is_date(date: &str) -> bool {
    let whole = match date.len() {
        4 => format!("{date}-01-01"),
        7 => format!("{date}-01"),
        _ => date.to_string(),
    };
    let parsed = NaiveDate::parse_from_str(&whole, "%Y-%m-%d");
    parsed.is_ok_and(|parsed| parsed.to_string() == whole)
}

/// Says something new. A tag replaces any broader ones, which it implies.
pub async fn add(new: NewTagging, txn: &LibWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    validate(&new, txn, ctx).await?;
    let tag = new.tag_id.map(|id| id.to_string());
    let done = txn.call(move |conn| {
        conn.execute(
            &format!(
                "WITH RECURSIVE up(id) AS (SELECT ?3 UNION {UP})
                 DELETE FROM tagging WHERE node_id = ?1 AND attr IS ?2 AND tag_id IN (SELECT id FROM up)"
            ),
            (&new.node_id, &new.attr, &tag),
        )?;
        conn.execute(
            "INSERT INTO tagging (node_id, attr, tag_id, value, note) VALUES (?, ?, ?, ?, ?)",
            (&new.node_id, &new.attr, &tag, &new.value, &new.note),
        )
    });
    done.await?;
    Ok(())
}

/// Takes back everything said with an attr.
pub async fn delete_with(attr: &str, txn: &LibWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let attr = attr.to_string();
    txn.call(move |conn| conn.execute("DELETE FROM tagging WHERE attr = ?", [attr]))
        .await?;
    Ok(())
}
