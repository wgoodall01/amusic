//! Derived queries, kept out of the schema on purpose. [`PRELUDE`] is a set of CTEs any
//! query can lean on: prepend it and SELECT from whichever you need (SQLite only
//! evaluates the CTEs a statement references).
//!
//! | CTE | Meaning |
//! |---|---|
//! | `comp_ancestor` | (comp_id, ancestor_id, depth), depth 0 = self |
//! | `comp_path` | (id, work_id, path, depth): "Work › Part › Movement" |
//! | `knows_about` | THE search rule (node_id, about_id): a thing knows about itself, the work it belongs to, the recording it is part of, and the music it performs |
//! | `tag_closure` | (tag_id, implied_id, depth) |
//! | `node_tag` | effective tags: (node_id, tag_id, depth, inherited, via_id) |
//! | `node_attribute` | effective attributes: own values, else inherited |
//! | `node_link` | links of a thing or of anything it knows about |
//! | `span_interval` | spans with effective ends, seconds, and name (own or the comp's) |
//! | `rec_comp` | which recs perform (some of) which comps, ancestors included |
//! | `span_for_comp` | playback resolution: exact, within, superset |
//! | `rec_duration` | (rec_id, length_s, spans, files) |
//!
//! Everything here is synchronous and takes a raw `rusqlite::Connection`; call it inside
//! [`Connection::call`](derepo::sqlite::Connection::call).

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use derepo::sqlite::rusqlite::{self, Connection, OptionalExtension, Row, params_from_iter};
use derepo::{Model, QueryError, Sql, SqlValue, sql};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{
    Comp, CompId, LinkId, Media, NodeId, NodeKind, Rec, RecId, Span, Tag, TagId, normalize_handle,
};

pub const PRELUDE: &str = r#"WITH RECURSIVE
comp_ancestor(comp_id, ancestor_id, depth) AS (
  SELECT id, id, 0 FROM comp
  UNION ALL
  SELECT a.comp_id, c.parent_id, a.depth + 1 FROM comp_ancestor a JOIN comp c ON c.id = a.ancestor_id WHERE c.parent_id IS NOT NULL
),
comp_path(id, work_id, path, depth) AS (
  SELECT id, id, name, 0 FROM comp WHERE parent_id IS NULL
  UNION ALL
  SELECT c.id, p.work_id, p.path || ' › ' || c.name, p.depth + 1 FROM comp c JOIN comp_path p ON c.parent_id = p.id
),
knows_about(node_id, about_id) AS (
  SELECT id, id FROM node_v WHERE kind <> 'comp'
  UNION
  SELECT comp_id, ancestor_id FROM comp_ancestor
  UNION
  SELECT s.id, ca.ancestor_id FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id
  UNION
  SELECT s.id, s.rec_id FROM span s
  UNION
  SELECT s.rec_id, s.id FROM span s
  UNION
  SELECT s.rec_id, ca.ancestor_id FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id
),
tag_closure(tag_id, implied_id, depth) AS (
  SELECT id, id, 0 FROM tag
  UNION
  SELECT c.tag_id, i.implied_tag_id, c.depth + 1 FROM tag_closure c JOIN tag_implication i ON i.tag_id = c.implied_id WHERE c.depth < 16
),
node_tag(node_id, tag_id, depth, inherited, via_id) AS (
  SELECT k.node_id, tc.implied_id, MIN(tc.depth), MIN(k.about_id <> k.node_id), MIN(g.tag_id)
  FROM knows_about k JOIN tagging g ON g.node_id = k.about_id JOIN tag_closure tc ON tc.tag_id = g.tag_id
  GROUP BY k.node_id, tc.implied_id
),
node_attribute(node_id, key, value, from_id, inherited) AS (
  SELECT k.node_id, p.key, p.value, k.about_id, (k.about_id <> k.node_id)
  FROM knows_about k JOIN attribute p ON p.node_id = k.about_id
  WHERE k.about_id = k.node_id
     OR NOT EXISTS (SELECT 1 FROM attribute o WHERE o.node_id = k.node_id AND o.key = p.key)
),
node_link(node_id, link_id, kind, on_id, to_id, label, sort_order, other_id, outgoing, inherited, via_id) AS (
  SELECT k.node_id, l.id, l.kind, l.on_id, l.to_id, l.label, l.sort_order,
         CASE WHEN l.on_id = k.about_id THEN l.to_id ELSE l.on_id END,
         (l.on_id = k.about_id), (k.about_id <> k.node_id), k.about_id
  FROM knows_about k JOIN link l ON l.on_id = k.about_id OR l.to_id = k.about_id
),
span_interval(id, rec_id, sort_order, media_id, comp_id, name, start_sample, end_sample, to_media_end, length_samples, start_s, end_s, length_s) AS (
  SELECT s.id, s.rec_id, s.sort_order, s.media_id, s.comp_id, COALESCE(s.name, c.name), s.start_sample,
         COALESCE(s.end_sample, m.duration_samples), s.end_sample IS NULL,
         COALESCE(s.end_sample, m.duration_samples) - s.start_sample,
         s.start_sample * 1.0 / m.sample_rate,
         COALESCE(s.end_sample, m.duration_samples) * 1.0 / m.sample_rate,
         (COALESCE(s.end_sample, m.duration_samples) - s.start_sample) * 1.0 / m.sample_rate
  FROM span s JOIN media m ON m.id = s.media_id LEFT JOIN comp c ON c.id = s.comp_id
),
rec_comp(rec_id, comp_id) AS (
  SELECT DISTINCT s.rec_id, ca.ancestor_id FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id
),
span_for_comp(comp_id, rec_id, span_id, sort_order, relation) AS (
  SELECT c.id, s.rec_id, s.id, s.sort_order,
         CASE WHEN s.comp_id = c.id THEN 'exact'
              WHEN EXISTS (SELECT 1 FROM comp_ancestor a WHERE a.comp_id = s.comp_id AND a.ancestor_id = c.id) THEN 'within'
              ELSE 'superset' END
  FROM comp c JOIN span s
    ON s.comp_id = c.id
    OR s.comp_id IN (SELECT comp_id FROM comp_ancestor WHERE ancestor_id = c.id)
    OR s.comp_id IN (SELECT ancestor_id FROM comp_ancestor WHERE comp_id = c.id)
),
rec_duration(rec_id, length_s, spans, files) AS (
  SELECT rec_id, SUM(length_s), COUNT(*), COUNT(DISTINCT media_id) FROM span_interval GROUP BY rec_id
)
"#;

/// Prepend the prelude to a SELECT.
pub fn with_prelude(select: &str) -> String {
    format!("{PRELUDE}\n{select}")
}

/// Subselect for a thing's first handle, given the alias of a table whose `id` is the thing.
fn first_handle(alias: &str) -> String {
    format!("(SELECT h.handle FROM handle h WHERE h.node_id = {alias}.id ORDER BY h.id LIMIT 1)")
}

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(", ")
}

/// `(?, ?, …)` with one text bind per item, for `IN` lists in [`sql!`] fragments.
fn sql_in<I: IntoIterator<Item = String>>(items: I) -> Sql {
    let mut s = Sql::new();
    s.push_str("(");
    for (i, v) in items.into_iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_bind(SqlValue::Text(v));
    }
    s.push_str(")");
    s
}

fn parse_col<T>(row: &Row<'_>, idx: usize) -> rusqlite::Result<T>
where
    T: FromStr,
    T::Err: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let s: String = row.get(idx)?;
    s.parse().map_err(|e: T::Err| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, e.into())
    })
}

/// Run a hand-written query whose result columns are a model's columns.
pub fn models<T: Model>(conn: &Connection, sql: Sql) -> Result<Vec<T>, QueryError> {
    let rows = derepo::sqlite::fetch_all(conn, sql, T::columns())?;
    rows.into_iter()
        .map(|row| derepo::from_column_map(row).map_err(|e| QueryError::Deserialize(e.to_string())))
        .collect()
}

// ---- things ---------------------------------------------------------------------------

/// A thing, briefly: enough to show it and link to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct NodeRef {
    pub id: NodeId,
    pub kind: NodeKind,
    /// Null only for spans that take their comp's name.
    pub name: Option<String>,
    /// The thing's first handle, if it has one.
    pub handle: Option<String>,
}

fn row_to_node_ref(row: &Row<'_>) -> rusqlite::Result<NodeRef> {
    Ok(NodeRef {
        id: parse_col(row, 0)?,
        kind: parse_col(row, 1)?,
        name: row.get(2)?,
        handle: row.get(3)?,
    })
}

/// Look a thing up by id.
pub fn node_ref(conn: &Connection, id: NodeId) -> rusqlite::Result<Option<NodeRef>> {
    conn.query_row(
        &format!(
            "SELECT n.id, n.kind, n.name, {} FROM node_v n WHERE n.id = ?1",
            first_handle("n")
        ),
        [id.to_string()],
        row_to_node_ref,
    )
    .optional()
}

/// Look several things up by id.
pub fn node_refs<'a>(
    conn: &Connection,
    ids: impl IntoIterator<Item = &'a NodeId>,
) -> rusqlite::Result<HashMap<NodeId, NodeRef>> {
    let keys: Vec<String> = ids
        .into_iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .map(ToString::to_string)
        .collect();
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT n.id, n.kind, n.name, {} FROM node_v n WHERE n.id IN ({})",
        first_handle("n"),
        placeholders(keys.len())
    ))?;
    let rows = stmt.query_map(params_from_iter(&keys), row_to_node_ref)?;
    rows.map(|r| r.map(|n| (n.id, n))).collect()
}

/// Resolve a term: an id, or a handle ("Mahler" normalises to `mahler`).
pub fn resolve(conn: &Connection, term: &str) -> rusqlite::Result<Option<NodeRef>> {
    let term = term.trim();
    if let Ok(id) = term.parse::<NodeId>() {
        return node_ref(conn, id);
    }
    let Ok(handle) = normalize_handle(term) else {
        return Ok(None);
    };
    let id: Option<String> = conn
        .query_row(
            "SELECT node_id FROM handle WHERE handle = ?1",
            [handle],
            |r| r.get(0),
        )
        .optional()?;
    match id {
        Some(id) => {
            let id = id.parse::<NodeId>().map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;
            node_ref(conn, id)
        }
        None => Ok(None),
    }
}

/// A tag a thing effectively carries, with where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EffectiveTag {
    pub id: TagId,
    pub handle: Option<String>,
    pub name: String,
    pub category: String,
    /// True when the tag comes from something this thing knows about (its work, its rec,
    /// the music it performs) rather than from the thing itself.
    pub inherited: bool,
    /// True when the tag is implied by another tag rather than asserted.
    pub implied: bool,
    /// The asserted tag this one came through (itself, when asserted directly).
    pub via: TagId,
}

/// An attribute a thing effectively has: its own value, or an inherited one when it has no
/// value of its own for that key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EffectiveAttribute {
    pub key: String,
    pub value: String,
    pub inherited: bool,
    /// The thing the value is set on.
    pub from: NodeId,
}

/// A link as seen from one thing: the edge, both ends, and how the thing got it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LinkView {
    pub id: LinkId,
    /// The link kind: `composed_by`, `conducted_by`, …
    pub kind: String,
    pub label: Option<String>,
    pub sort_order: Option<String>,
    pub on: NodeRef,
    pub to: NodeRef,
    /// True when the link starts at this thing (or at what it inherited the link from).
    pub outgoing: bool,
    /// True when the link belongs to something this thing knows about, not the thing itself.
    pub inherited: bool,
    /// The thing the link is attached to (itself, unless inherited).
    pub via: NodeId,
}

/// Everything attached to a thing: handles, effective tags, effective attributes, links.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct NodeDetail {
    /// In the order written; the first is the one shown, the rest are aliases.
    pub handles: Vec<String>,
    pub tags: Vec<EffectiveTag>,
    pub attributes: Vec<EffectiveAttribute>,
    pub links: Vec<LinkView>,
}

/// Load details for many things at once (four queries, however many things).
pub fn details(conn: &Connection, ids: &[NodeId]) -> rusqlite::Result<HashMap<NodeId, NodeDetail>> {
    let mut out: HashMap<NodeId, NodeDetail> =
        ids.iter().map(|id| (*id, NodeDetail::default())).collect();
    if ids.is_empty() {
        return Ok(out);
    }
    let keys: Vec<String> = out.keys().map(ToString::to_string).collect();
    let ph = placeholders(keys.len());

    let mut stmt = conn.prepare(&format!(
        "SELECT node_id, handle FROM handle WHERE node_id IN ({ph}) ORDER BY id"
    ))?;
    let mut rows = stmt.query(params_from_iter(&keys))?;
    while let Some(row) = rows.next()? {
        let id: NodeId = parse_col(row, 0)?;
        if let Some(d) = out.get_mut(&id) {
            d.handles.push(row.get(1)?);
        }
    }

    let mut stmt = conn.prepare(&with_prelude(&format!(
        "SELECT nt.node_id, nt.tag_id, t.name, t.category, nt.inherited, nt.depth, nt.via_id, {}
         FROM node_tag nt JOIN tag t ON t.id = nt.tag_id
         WHERE nt.node_id IN ({ph}) ORDER BY t.category, t.name",
        first_handle("t")
    )))?;
    let mut rows = stmt.query(params_from_iter(&keys))?;
    while let Some(row) = rows.next()? {
        let id: NodeId = parse_col(row, 0)?;
        let tag = EffectiveTag {
            id: parse_col(row, 1)?,
            name: row.get(2)?,
            category: row.get(3)?,
            inherited: row.get::<_, i64>(4)? != 0,
            implied: row.get::<_, i64>(5)? > 0,
            via: parse_col(row, 6)?,
            handle: row.get(7)?,
        };
        if let Some(d) = out.get_mut(&id) {
            d.tags.push(tag);
        }
    }

    let mut stmt = conn.prepare(&with_prelude(&format!(
        "SELECT node_id, key, value, from_id, inherited FROM node_attribute WHERE node_id IN ({ph}) ORDER BY key, value"
    )))?;
    let mut rows = stmt.query(params_from_iter(&keys))?;
    while let Some(row) = rows.next()? {
        let id: NodeId = parse_col(row, 0)?;
        let prop = EffectiveAttribute {
            key: row.get(1)?,
            value: row.get(2)?,
            from: parse_col(row, 3)?,
            inherited: row.get::<_, i64>(4)? != 0,
        };
        if let Some(d) = out.get_mut(&id) {
            d.attributes.push(prop);
        }
    }

    struct RawLink {
        node: NodeId,
        id: LinkId,
        kind: String,
        on: NodeId,
        to: NodeId,
        label: Option<String>,
        sort_order: Option<String>,
        outgoing: bool,
        inherited: bool,
        via: NodeId,
    }
    let mut stmt = conn.prepare(&with_prelude(&format!(
        "SELECT node_id, link_id, kind, on_id, to_id, label, sort_order, outgoing, inherited, via_id
         FROM node_link WHERE node_id IN ({ph}) ORDER BY inherited, kind, sort_order, link_id"
    )))?;
    let mut rows = stmt.query(params_from_iter(&keys))?;
    let mut raw = Vec::new();
    while let Some(row) = rows.next()? {
        raw.push(RawLink {
            node: parse_col(row, 0)?,
            id: parse_col(row, 1)?,
            kind: row.get(2)?,
            on: parse_col(row, 3)?,
            to: parse_col(row, 4)?,
            label: row.get(5)?,
            sort_order: row.get(6)?,
            outgoing: row.get::<_, i64>(7)? != 0,
            inherited: row.get::<_, i64>(8)? != 0,
            via: parse_col(row, 9)?,
        });
    }
    let ends = node_refs(conn, raw.iter().flat_map(|l| [&l.on, &l.to]))?;
    let dangling = |id: NodeId| NodeRef {
        id,
        kind: id.kind(),
        name: None,
        handle: None,
    };
    for l in raw {
        let view = LinkView {
            id: l.id,
            kind: l.kind,
            label: l.label,
            sort_order: l.sort_order,
            on: ends.get(&l.on).cloned().unwrap_or_else(|| dangling(l.on)),
            to: ends.get(&l.to).cloned().unwrap_or_else(|| dangling(l.to)),
            outgoing: l.outgoing,
            inherited: l.inherited,
            via: l.via,
        };
        if let Some(d) = out.get_mut(&l.node) {
            d.links.push(view);
        }
    }
    Ok(out)
}

/// Load the details of one thing.
pub fn detail(conn: &Connection, id: NodeId) -> rusqlite::Result<NodeDetail> {
    Ok(details(conn, &[id])?.remove(&id).unwrap_or_default())
}

// ---- comps ----------------------------------------------------------------------------

/// A comp with its details and its children, recursively.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CompNode {
    pub comp: Comp,
    pub detail: NodeDetail,
    /// In `sort_order`.
    #[schema(no_recursion)]
    pub children: Vec<CompNode>,
}

/// A span with its details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SpanView {
    pub span: Span,
    pub detail: NodeDetail,
}

/// A rec with its details, its spans in playback order, and the media files they use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RecBundle {
    pub rec: Rec,
    pub detail: NodeDetail,
    pub spans: Vec<SpanView>,
    /// Every media file referenced by `spans`, once each.
    pub media: Vec<Media>,
}

/// A comp with everything related: where it sits in its work, its whole subtree, and
/// every recording that performs it, a part of it, or a whole it is part of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct CompFull {
    pub comp: Comp,
    pub detail: NodeDetail,
    /// The comps above this one, root work first. Empty for a work.
    pub ancestors: Vec<Comp>,
    /// Direct children, each with its own subtree, in `sort_order`.
    pub children: Vec<CompNode>,
    /// Recs whose spans perform this comp exactly, a descendant of it (`within`), or an
    /// ancestor of it uncut (`superset`).
    pub recs: Vec<RecBundle>,
}

/// A rec with everything related: its spans and media, and every work its spans perform,
/// as full trees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RecFull {
    pub rec: Rec,
    pub detail: NodeDetail,
    pub spans: Vec<SpanView>,
    pub media: Vec<Media>,
    /// The root works of every comp this rec's spans perform, with their whole trees.
    pub comps: Vec<CompNode>,
}

/// The comps above `id`, root first. Empty for a work or an unknown id.
pub fn comp_ancestors(conn: &Connection, id: CompId) -> Result<Vec<Comp>, QueryError> {
    let id = id.to_string();
    models(
        conn,
        sql!(
            "{PRELUDE:raw}
             SELECT c.id, c.parent_id, c.sort_order, c.name, c.description
             FROM comp_ancestor a JOIN comp c ON c.id = a.ancestor_id
             WHERE a.comp_id = {id} AND a.depth > 0 ORDER BY a.depth DESC"
        ),
    )
}

/// `root` and every comp below it, ordered so siblings come out in `sort_order`.
pub fn comp_subtree(conn: &Connection, root: CompId) -> Result<Vec<Comp>, QueryError> {
    let root = root.to_string();
    models(
        conn,
        sql!(
            "{PRELUDE:raw}
             SELECT c.id, c.parent_id, c.sort_order, c.name, c.description FROM comp c
             WHERE c.id IN (SELECT comp_id FROM comp_ancestor WHERE ancestor_id = {root})
             ORDER BY c.sort_order, c.name"
        ),
    )
}

/// Arrange a flat list of comps into the children of `parent`, recursively, pulling each
/// comp's detail out of `details`.
fn build_tree(
    comps: &mut HashMap<Option<CompId>, Vec<Comp>>,
    parent: CompId,
    details: &mut HashMap<NodeId, NodeDetail>,
) -> Vec<CompNode> {
    let mut children = comps.remove(&Some(parent)).unwrap_or_default();
    children.sort_by(|a, b| {
        a.sort_order
            .cmp(&b.sort_order)
            .then_with(|| a.name.cmp(&b.name))
    });
    children
        .into_iter()
        .map(|comp| {
            let id = comp.id;
            let detail = details.remove(&id.into()).unwrap_or_default();
            let children = build_tree(comps, id, details);
            CompNode {
                comp,
                detail,
                children,
            }
        })
        .collect()
}

/// A comp, its details, and its whole subtree.
pub fn comp_tree(conn: &Connection, root: CompId) -> Result<Option<CompNode>, QueryError> {
    let subtree = comp_subtree(conn, root)?;
    let Some(pos) = subtree.iter().position(|c| c.id == root) else {
        return Ok(None);
    };
    let mut subtree = subtree;
    let comp = subtree.remove(pos);
    let mut ids: Vec<NodeId> = subtree.iter().map(|c| c.id.into()).collect();
    ids.push(comp.id.into());
    let mut details = details(conn, &ids)?;
    let detail = details.remove(&comp.id.into()).unwrap_or_default();
    let mut by_parent: HashMap<Option<CompId>, Vec<Comp>> = HashMap::new();
    for c in subtree {
        by_parent.entry(c.parent_id).or_default().push(c);
    }
    let children = build_tree(&mut by_parent, root, &mut details);
    Ok(Some(CompNode {
        comp,
        detail,
        children,
    }))
}

/// Recs with their details, spans and media. Recs come back in name order.
pub fn rec_bundles(conn: &Connection, rec_ids: &[RecId]) -> Result<Vec<RecBundle>, QueryError> {
    if rec_ids.is_empty() {
        return Ok(Vec::new());
    }
    let keys: Vec<String> = rec_ids.iter().map(ToString::to_string).collect();
    let ids = sql_in(keys.clone());
    let recs: Vec<Rec> = models(
        conn,
        sql!("SELECT * FROM rec WHERE id IN {ids:sql} ORDER BY name, id"),
    )?;
    let ids = sql_in(keys.clone());
    let spans: Vec<Span> = models(
        conn,
        sql!("SELECT * FROM span WHERE rec_id IN {ids:sql} ORDER BY rec_id, sort_order"),
    )?;
    let ids = sql_in(keys);
    let media: Vec<Media> = models(
        conn,
        sql!(
            "SELECT * FROM media WHERE id IN (SELECT media_id FROM span WHERE rec_id IN {ids:sql}) ORDER BY name, id"
        ),
    )?;
    let ids: Vec<NodeId> = recs
        .iter()
        .map(|r| NodeId::from(r.id))
        .chain(spans.iter().map(|s| NodeId::from(s.id)))
        .collect();
    let mut details = details(conn, &ids)?;
    let mut spans_by_rec: HashMap<RecId, Vec<SpanView>> = HashMap::new();
    for span in spans {
        let detail = details.remove(&span.id.into()).unwrap_or_default();
        spans_by_rec
            .entry(span.rec_id)
            .or_default()
            .push(SpanView { span, detail });
    }
    let media_by_id: HashMap<MediaId, Media> = media.into_iter().map(|m| (m.id, m)).collect();
    Ok(recs
        .into_iter()
        .map(|rec| {
            let detail = details.remove(&rec.id.into()).unwrap_or_default();
            let spans = spans_by_rec.remove(&rec.id).unwrap_or_default();
            let mut seen = HashSet::new();
            let media = spans
                .iter()
                .filter(|s| seen.insert(s.span.media_id))
                .filter_map(|s| media_by_id.get(&s.span.media_id).cloned())
                .collect();
            RecBundle {
                rec,
                detail,
                spans,
                media,
            }
        })
        .collect())
}
use super::MediaId;

/// Everything about a comp. `None` if there is no such comp.
pub fn comp_full(conn: &Connection, id: CompId) -> Result<Option<CompFull>, QueryError> {
    let Some(CompNode {
        comp,
        detail,
        children,
    }) = comp_tree(conn, id)?
    else {
        return Ok(None);
    };
    let ancestors = comp_ancestors(conn, id)?;
    let mut stmt = conn.prepare(&with_prelude(
        "SELECT DISTINCT rec_id FROM span_for_comp WHERE comp_id = ?1",
    ))?;
    let rec_ids: Vec<RecId> = stmt
        .query_map([id.to_string()], |r| parse_col(r, 0))?
        .collect::<rusqlite::Result<_>>()?;
    let recs = rec_bundles(conn, &rec_ids)?;
    Ok(Some(CompFull {
        comp,
        detail,
        ancestors,
        children,
        recs,
    }))
}

/// Everything about a rec. `None` if there is no such rec.
pub fn rec_full(conn: &Connection, id: RecId) -> Result<Option<RecFull>, QueryError> {
    let Some(RecBundle {
        rec,
        detail,
        spans,
        media,
    }) = rec_bundles(conn, &[id])?.into_iter().next()
    else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(&with_prelude(
        "SELECT DISTINCT p.work_id FROM comp_path p
         WHERE p.id IN (SELECT comp_id FROM span WHERE rec_id = ?1 AND comp_id IS NOT NULL)
         ORDER BY (SELECT MIN(sort_order) FROM span WHERE rec_id = ?1 AND comp_id IN (SELECT id FROM comp_path WHERE work_id = p.work_id))",
    ))?;
    let roots: Vec<CompId> = stmt
        .query_map([id.to_string()], |r| parse_col(r, 0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut comps = Vec::with_capacity(roots.len());
    for root in roots {
        if let Some(tree) = comp_tree(conn, root)? {
            comps.push(tree);
        }
    }
    Ok(Some(RecFull {
        rec,
        detail,
        spans,
        media,
        comps,
    }))
}

/// The tags a tag implies directly, and the tags that directly imply it.
pub fn tag_neighbours(conn: &Connection, id: TagId) -> Result<(Vec<Tag>, Vec<Tag>), QueryError> {
    let key = id.to_string();
    let implies = models(
        conn,
        sql!(
            "SELECT t.* FROM tag_implication i JOIN tag t ON t.id = i.implied_tag_id WHERE i.tag_id = {} ORDER BY t.name",
            key.clone()
        ),
    )?;
    let implied_by = models(
        conn,
        sql!(
            "SELECT t.* FROM tag_implication i JOIN tag t ON t.id = i.tag_id WHERE i.implied_tag_id = {key} ORDER BY t.name"
        ),
    )?;
    Ok((implies, implied_by))
}

// ---- writes ---------------------------------------------------------------------------

/// Does a thing with this id exist?
pub fn exists(conn: &Connection, id: NodeId) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT 1 FROM {} WHERE id = ?1", id.kind().table()),
        [id.to_string()],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    /// Something still depends on the thing. The message says what.
    #[error("{0}")]
    InUse(String),
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
}

/// Delete a thing and what hangs off it: handles, links, taggings, attributes; a rec's
/// spans (last first); a comp's children (deepest first). A comp still performed by some
/// span, a media file still used, or a tag still applied or implied refuses to go. Run
/// inside a transaction.
pub fn delete_node(conn: &Connection, id: NodeId) -> Result<(), DeleteError> {
    let key = id.to_string();
    match id {
        NodeId::Comp(cid) => {
            let n: i64 = conn.query_row(
                &with_prelude("SELECT COUNT(*) FROM span WHERE comp_id IN (SELECT comp_id FROM comp_ancestor WHERE ancestor_id = ?1)"),
                [&key],
                |r| r.get(0),
            )?;
            if n > 0 {
                return Err(DeleteError::InUse(format!(
                    "comp {cid} or a part of it is performed by {n} span(s); re-cut or delete those recs first"
                )));
            }
            let mut stmt = conn.prepare("SELECT id FROM comp WHERE parent_id = ?1")?;
            let children: Vec<CompId> = stmt
                .query_map([&key], |r| parse_col(r, 0))?
                .collect::<rusqlite::Result<_>>()?;
            for child in children {
                delete_node(conn, child.into())?;
            }
        }
        NodeId::Rec(_) => {
            let mut stmt =
                conn.prepare("SELECT id FROM span WHERE rec_id = ?1 ORDER BY sort_order DESC")?;
            let spans: Vec<super::SpanId> = stmt
                .query_map([&key], |r| parse_col(r, 0))?
                .collect::<rusqlite::Result<_>>()?;
            for span in spans {
                delete_node(conn, span.into())?;
            }
        }
        NodeId::Tag(tid) => {
            let tagged: i64 = conn.query_row(
                "SELECT COUNT(*) FROM tagging WHERE tag_id = ?1",
                [&key],
                |r| r.get(0),
            )?;
            let implied: i64 = conn.query_row(
                "SELECT COUNT(*) FROM tag_implication WHERE tag_id = ?1 OR implied_tag_id = ?1",
                [&key],
                |r| r.get(0),
            )?;
            if tagged > 0 || implied > 0 {
                return Err(DeleteError::InUse(format!(
                    "tag {tid} is applied to {tagged} thing(s) and part of {implied} implication(s); remove those first"
                )));
            }
        }
        NodeId::Media(mid) => {
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM span WHERE media_id = ?1",
                [&key],
                |r| r.get(0),
            )?;
            if n > 0 {
                return Err(DeleteError::InUse(format!(
                    "media {mid} is used by {n} span(s)"
                )));
            }
        }
        NodeId::Span(_) | NodeId::Person(_) | NodeId::Group(_) => {}
    }
    conn.execute(
        &format!("DELETE FROM {} WHERE id = ?1", id.kind().table()),
        [&key],
    )?;
    conn.execute("DELETE FROM handle WHERE node_id = ?1", [&key])?;
    conn.execute("DELETE FROM link WHERE on_id = ?1 OR to_id = ?1", [&key])?;
    conn.execute("DELETE FROM tagging WHERE node_id = ?1", [&key])?;
    conn.execute("DELETE FROM attribute WHERE node_id = ?1", [&key])?;
    Ok(())
}
