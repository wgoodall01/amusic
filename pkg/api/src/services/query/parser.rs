//! The query language's syntax: a query string into [`Clause`]s.
//!
//! Terms are separated by whitespace; double quotes keep a stretch together
//! (`key="E minor"`). A leading `-` negates. A term with a comparison operator
//! (`=` `!=` `<` `>` `<=` `>=`) is an attribute term; anything else is a handle or id.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A comparison operator in an attribute term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum Op {
    #[serde(rename = "=")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = ">=")]
    Ge,
}

/// One parsed search term.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Clause {
    /// A handle or id: a tag to carry, or a thing to be linked to / be / be part of.
    Thing { term: String, negate: bool },
    /// An attribute comparison.
    Attribute {
        key: String,
        op: Op,
        value: String,
        negate: bool,
    },
}

fn strip_quotes(s: &str) -> &str {
    let s = s.strip_prefix('"').unwrap_or(s);
    s.strip_suffix('"').unwrap_or(s)
}

/// Split a query into raw tokens on whitespace, keeping double-quoted stretches together.
fn tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in query.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parse a query string into clauses.
pub fn parse(query: &str) -> Vec<Clause> {
    tokens(query)
        .into_iter()
        .map(|raw| {
            let (negate, tok) = match raw.strip_prefix('-') {
                Some(rest) if !rest.is_empty() => (true, rest.to_owned()),
                _ => (false, raw),
            };
            let key_end = tok
                .find(['=', '<', '>', '!'])
                .filter(|&i| i > 0 && !tok.starts_with('"'));
            match key_end {
                Some(i) => {
                    let key = tok[..i].trim().to_owned();
                    let rest = &tok[i..];
                    let (op, value) = if let Some(v) = rest.strip_prefix("<=") {
                        (Op::Le, v)
                    } else if let Some(v) = rest.strip_prefix(">=") {
                        (Op::Ge, v)
                    } else if let Some(v) = rest.strip_prefix("!=") {
                        (Op::Ne, v)
                    } else if let Some(v) = rest.strip_prefix('=') {
                        (Op::Eq, v)
                    } else if let Some(v) = rest.strip_prefix('<') {
                        (Op::Lt, v)
                    } else if let Some(v) = rest.strip_prefix('>') {
                        (Op::Gt, v)
                    } else {
                        return Clause::Thing {
                            term: strip_quotes(&tok).to_owned(),
                            negate,
                        };
                    };
                    Clause::Attribute {
                        key,
                        op,
                        value: strip_quotes(value.trim()).to_owned(),
                        negate,
                    }
                }
                None => Clause::Thing {
                    term: strip_quotes(&tok).to_owned(),
                    negate,
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_terms() {
        assert_eq!(
            parse(r#"wagner -incomplete key="E minor" composed>=1800 "string quartet""#),
            vec![
                Clause::Thing {
                    term: "wagner".into(),
                    negate: false
                },
                Clause::Thing {
                    term: "incomplete".into(),
                    negate: true
                },
                Clause::Attribute {
                    key: "key".into(),
                    op: Op::Eq,
                    value: "E minor".into(),
                    negate: false
                },
                Clause::Attribute {
                    key: "composed".into(),
                    op: Op::Ge,
                    value: "1800".into(),
                    negate: false
                },
                Clause::Thing {
                    term: "string quartet".into(),
                    negate: false
                },
            ]
        );
        assert_eq!(
            parse("opus!=110 -label=Decca"),
            vec![
                Clause::Attribute {
                    key: "opus".into(),
                    op: Op::Ne,
                    value: "110".into(),
                    negate: false
                },
                Clause::Attribute {
                    key: "label".into(),
                    op: Op::Eq,
                    value: "Decca".into(),
                    negate: true
                },
            ]
        );
        assert!(parse("   ").is_empty());
    }
}
