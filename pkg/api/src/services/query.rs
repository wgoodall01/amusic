//! Search over tags, links and attributes.
//!
//! ```text
//! wagner solti                recordings of Wagner conducted by Solti
//! string_quartet mode=minor -incomplete
//! composed>=1800 concerto
//! ```
//!
//! [`parser`] turns the query string into [`Clause`]s; [`search`] turns clauses into SQL
//! over the `knows_about` rule and runs it. Terms:
//!
//! - `handle`: the handle (or alias, or id) of a thing. If it is a tag, the result must be
//!   tagged with it (implications included). Otherwise the result must be linked to it, or
//!   be it, or be part of it.
//! - `key=value`: an attribute (also `!=` `<` `>` `<=` `>=`; numeric when the key is
//!   numeric). Quote values with spaces: `key="E minor"`.
//! - `-term`: negation.
//!
//! One rule decides what "the result has" means: a thing knows about itself, the work it
//! belongs to, the recording it is part of, and the music it performs (`knows_about` in
//! [`queries`](crate::model::queries)). So a recording of Walküre is linked to Wagner
//! through its spans' comps, and a movement is tagged `symphony` through its work.

pub mod parser;

use derepo::sqlite::rusqlite::{self, Connection};

pub use parser::{Clause, Op, parse};

use crate::model::NodeKind;
use crate::model::queries::{NodeRef, with_prelude};

/// Attribute keys whose values compare as numbers. Part of the vocabulary; moves to the
/// global schema configuration later.
pub const NUMERIC_KEYS: &[&str] = &[
    "number",
    "composed",
    "premiered",
    "recorded",
    "released",
    "born",
    "died",
    "founded",
    "chart_peak",
];

/// Kinds searched when none is given.
pub const DEFAULT_KINDS: &[NodeKind] = &[
    NodeKind::Comp,
    NodeKind::Rec,
    NodeKind::Person,
    NodeKind::Group,
];

fn op_sql(op: Op) -> &'static str {
    match op {
        Op::Eq => "=",
        Op::Ne => "!=",
        Op::Lt => "<",
        Op::Gt => ">",
        Op::Le => "<=",
        Op::Ge => ">=",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    #[error("unknown handle: {0}")]
    UnknownHandle(String),
    #[error("empty search")]
    Empty,
}

fn looks_numeric(s: &str) -> bool {
    s.parse::<f64>().is_ok()
}

/// Run a search. `kind` restricts results to one kind; the default is comps, recs, people
/// and groups. Results come back sorted by kind, then name.
pub fn search(
    conn: &Connection,
    query: &str,
    kind: Option<NodeKind>,
) -> Result<Result<Vec<NodeRef>, SearchError>, rusqlite::Error> {
    let clauses = parse(query);
    if clauses.is_empty() {
        return Ok(Err(SearchError::Empty));
    }
    let mut where_: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();
    let kinds: Vec<NodeKind> = kind
        .map(|k| vec![k])
        .unwrap_or_else(|| DEFAULT_KINDS.to_vec());
    where_.push(format!("n.kind IN ({})", vec!["?"; kinds.len()].join(", ")));
    params.extend(kinds.iter().map(|k| k.as_str().to_owned()));

    for clause in clauses {
        let (cond, negate) = match clause {
            Clause::Thing { term, negate } => {
                let Some(target) = crate::model::queries::resolve(conn, &term)? else {
                    return Ok(Err(SearchError::UnknownHandle(term)));
                };
                let id = target.id.to_string();
                if target.kind == NodeKind::Tag {
                    params.push(id);
                    ("EXISTS (SELECT 1 FROM node_tag nt WHERE nt.node_id = n.id AND nt.tag_id = ?)".to_owned(), negate)
                } else {
                    params.push(id.clone());
                    params.push(id);
                    (
                        "(EXISTS (SELECT 1 FROM knows_about k WHERE k.node_id = n.id AND k.about_id = ?) \
                          OR EXISTS (SELECT 1 FROM node_link nl WHERE nl.node_id = n.id AND nl.other_id = ?))"
                            .to_owned(),
                        negate,
                    )
                }
            }
            Clause::Attribute {
                key,
                op,
                value,
                negate,
            } => {
                let numeric = NUMERIC_KEYS.contains(&key.as_str())
                    || (looks_numeric(&value) && !matches!(op, Op::Eq | Op::Ne));
                params.push(key);
                params.push(value);
                let cond = if numeric {
                    format!(
                        "EXISTS (SELECT 1 FROM node_attribute np WHERE np.node_id = n.id AND np.key = ? AND CAST(np.value AS REAL) {} CAST(? AS REAL))",
                        op_sql(op)
                    )
                } else {
                    format!(
                        "EXISTS (SELECT 1 FROM node_attribute np WHERE np.node_id = n.id AND np.key = ? AND np.value {} ? COLLATE NOCASE)",
                        op_sql(op)
                    )
                };
                (cond, negate)
            }
        };
        where_.push(if negate { format!("NOT {cond}") } else { cond });
    }

    let sql = with_prelude(&format!(
        "SELECT n.id, n.kind, n.name, (SELECT h.handle FROM handle h WHERE h.node_id = n.id ORDER BY h.id LIMIT 1)
         FROM node_v n WHERE {} ORDER BY n.kind, n.name",
        where_.join(" AND ")
    ));
    let mut stmt = conn.prepare(&sql)?;
    let hits = stmt
        .query_map(rusqlite::params_from_iter(&params), |row| {
            let id: String = row.get(0)?;
            let kind: String = row.get(1)?;
            Ok(NodeRef {
                id: id.parse().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?,
                kind: kind.parse().map_err(|e: String| {
                    rusqlite::Error::FromSqlConversionFailure(
                        1,
                        rusqlite::types::Type::Text,
                        e.into(),
                    )
                })?,
                name: row.get(2)?,
                handle: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Ok(hits))
}
