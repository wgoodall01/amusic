//! The data model: one derepo [`Model`] per table. Things (comp, rec, span, media,
//! person, group, tag), their handles, and the three ways things connect: links,
//! taggings, attributes. Derived queries live in [`queries`]; search in
//! [`services::query`](crate::services::query).
//!
//! Ordering columns (`sort_order`) are fractional-indexing strings that sort
//! lexicographically. There are no foreign keys; deletes and cascades are the
//! application's job (see the `api` module).

pub mod ids;
pub mod queries;

use derepo::Model;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use utoipa::ToSchema;

pub use ids::*;

/// A piece of music. Hierarchical: a movement's parent is its symphony. A comp with no
/// parent is a work. `sort_order` orders siblings and is required when there is a parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "comp")]
pub struct Comp {
    #[derepo(pk)]
    pub id: CompId,
    /// The containing comp, or null for a work.
    pub parent_id: Option<CompId>,
    /// Position among siblings; a fractional-indexing key. Required when `parent_id` is set.
    pub sort_order: Option<String>,
    /// Canonical title, usually in the original language.
    pub name: String,
    pub description: Option<String>,
}
derepo::index!(Comp; "comp_parent" => index(parent_id, sort_order));

/// One performance, played end to end. Its structure is its spans, its people are links,
/// its facts are attributes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "rec")]
pub struct Rec {
    #[derepo(pk)]
    pub id: RecId,
    /// Performers and year, e.g. "Rattle / Berlin Philharmonic, 2002".
    pub name: String,
    pub description: Option<String>,
}
derepo::index!(Rec;);

/// A file. Offsets elsewhere are in this file's samples (one PCM value per channel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "media")]
pub struct Media {
    #[derepo(pk)]
    pub id: MediaId,
    /// The track title as imported.
    pub name: String,
    /// `audio` or `video`.
    pub kind: String,
    pub location: Option<String>,
    pub sample_rate: Option<i64>,
    /// Estimated from milliseconds on import; exact once the file has been probed.
    pub duration_samples: Option<i64>,
    pub channels: Option<i64>,
    pub bit_depth: Option<i64>,
    pub codec: Option<String>,
    pub container: Option<String>,
    pub bit_rate: Option<i64>,
    pub size_bytes: Option<i64>,
    pub encoder_delay_samples: Option<i64>,
    pub encoder_padding_samples: Option<i64>,
    pub content_hash: Option<String>,
    pub description: Option<String>,
}
derepo::index!(Media;);

/// A half-open sample range `[start_sample, end_sample)` of one media file, in one rec,
/// performing one comp, or none (applause, intermission), in which case `name` says
/// what it is. `end_sample` null means to the end of the file. Geometry is immutable;
/// a rec's spans are replaced wholesale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "span")]
pub struct Span {
    #[derepo(pk)]
    pub id: SpanId,
    pub rec_id: RecId,
    /// Position in the rec's playback order; a fractional-indexing key.
    pub sort_order: String,
    pub media_id: MediaId,
    pub start_sample: i64,
    pub end_sample: Option<i64>,
    pub comp_id: Option<CompId>,
    /// Required only when there is no comp; otherwise the comp's name serves.
    pub name: Option<String>,
    pub description: Option<String>,
}
derepo::index!(Span;
    "span_rec_sort" => unique(rec_id, sort_order),
    "span_media" => index(media_id, start_sample),
    "span_comp" => index(comp_id),
);

/// A person, in any role: composer, conductor, singer, poet. Roles are links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "person")]
pub struct Person {
    #[derepo(pk)]
    pub id: PersonId,
    pub name: String,
    /// Surname first, for sorting.
    pub sort_name: Option<String>,
    pub description: Option<String>,
}
derepo::index!(Person;);

/// An orchestra, choir, quartet, band, duo. The table is `grp` because `group` is a
/// SQL keyword.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "grp")]
pub struct Group {
    #[derepo(pk)]
    pub id: GroupId,
    pub name: String,
    pub sort_name: Option<String>,
    pub description: Option<String>,
}
derepo::index!(Group;);

/// A boolean label. `name` is what the UI shows ("string quartet"); the tag's handle
/// (`string_quartet`) is what people type. `category` groups tags for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "tag")]
pub struct Tag {
    #[derepo(pk)]
    pub id: TagId,
    pub name: String,
    /// form, genre, era, instrumentation, voice, performance, theme, role, meta.
    pub category: String,
    pub description: Option<String>,
}
derepo::index!(Tag; "tag_category" => index(category, name));

/// A typed name for a thing: `mahler`, `vpo`, `concerto`. Unique across all kinds. A
/// thing may have several; the first written is the one shown, the rest are aliases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "handle")]
pub struct Handle {
    #[derepo(pk)]
    pub id: HandleId,
    /// Lower snake case, `[a-z0-9_]`, starting with a letter or digit.
    pub handle: String,
    pub node_id: NodeId,
}
derepo::index!(Handle;
    "handle_unique" => unique(handle),
    "handle_node" => index(node_id),
);

/// A directed edge of some kind with a free-text label, read "on_id <kind> to_id": rec
/// `conducted_by` Solti; rec `sung_by` Nilsson "Brünnhilde (soprano)". `sort_order` is
/// billing order among a thing's links of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "link")]
pub struct Link {
    #[derepo(pk)]
    pub id: LinkId,
    /// Lower snake case: `composed_by`, `conducted_by`, `member_of`, …
    pub kind: String,
    pub on_id: NodeId,
    pub to_id: NodeId,
    /// Instrument, voice type, or "character (voice type)". Not searchable.
    pub label: Option<String>,
    pub sort_order: Option<String>,
}
derepo::index!(Link;
    "link_on" => index(on_id, kind),
    "link_to" => index(to_id, kind),
);

/// A tag on a thing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "tagging")]
pub struct Tagging {
    #[derepo(pk)]
    pub id: TaggingId,
    pub node_id: NodeId,
    pub tag_id: TagId,
}
derepo::index!(Tagging;
    "tagging_unique" => unique(node_id, tag_id),
    "tagging_tag" => index(tag_id),
);

/// Tagging X also means Y. Transitive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "tag_implication")]
pub struct TagImplication {
    #[derepo(pk)]
    pub id: TagImplicationId,
    pub tag_id: TagId,
    pub implied_tag_id: TagId,
}
derepo::index!(TagImplication;
    "tag_implication_unique" => unique(tag_id, implied_tag_id),
    "tag_implication_implied" => index(implied_tag_id),
);

/// A `key=value` fact on a thing: `key=E minor`, `composed=1741`. Several values per key
/// are allowed; an identical repeat is refused. Values are strings; search knows which
/// keys are numeric.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "attribute")]
pub struct Attribute {
    #[derepo(pk)]
    pub id: AttributeId,
    pub node_id: NodeId,
    /// Lower snake case, `[a-z0-9_]`.
    pub key: String,
    pub value: String,
}
derepo::index!(Attribute;
    "attribute_unique" => unique(node_id, key, value),
    "attribute_key" => index(key, value),
);

/// Error from [`normalize_handle`] or [`validate_snake`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("cannot make a handle from {0:?}")]
    Unusable(String),
    #[error("{what} {0:?} must be lower snake case ([a-z0-9_], starting with a letter or digit)", what = .1)]
    NotSnake(String, &'static str),
}

/// Turn a display string into a handle: strip accents, lowercase, `&` to `and`, runs of
/// anything else to `_`. "Strauss, Richard" becomes `strauss_richard`.
pub fn normalize_handle(raw: &str) -> Result<String, NameError> {
    let folded: String = raw
        .nfkd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect::<String>()
        .to_lowercase()
        .replace('&', " and ");
    let mut out = String::with_capacity(folded.len());
    for c in folded.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_end_matches('_').to_owned();
    if out
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric())
    {
        return Err(NameError::Unusable(raw.to_owned()));
    }
    Ok(out)
}

/// Check that a link kind or attribute key is already lower snake case. These are not
/// normalised: a vocabulary should be typed exactly.
pub fn validate_snake(s: &str, what: &'static str) -> Result<(), NameError> {
    let ok = s
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(NameError::NotSnake(s.to_owned(), what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_normalise() {
        assert_eq!(
            normalize_handle("Strauss, Richard").unwrap(),
            "strauss_richard"
        );
        assert_eq!(normalize_handle("Dvořák").unwrap(), "dvorak");
        assert_eq!(
            normalize_handle("Flanders & Swann").unwrap(),
            "flanders_and_swann"
        );
        assert_eq!(
            normalize_handle("  String Quartet  ").unwrap(),
            "string_quartet"
        );
        assert_eq!(normalize_handle("mahler").unwrap(), "mahler");
        assert!(normalize_handle("---").is_err());
        assert!(normalize_handle("").is_err());
    }

    #[test]
    fn snake_validation() {
        assert!(validate_snake("composed_by", "link kind").is_ok());
        assert!(validate_snake("Composed", "link kind").is_err());
        assert!(validate_snake("_x", "key").is_err());
        assert!(validate_snake("", "key").is_err());
    }

    #[test]
    fn model_columns_match_the_schema() {
        use derepo::Columns;
        assert_eq!(
            Link::columns().iter().map(|c| c.name).collect::<Vec<_>>(),
            ["id", "kind", "on_id", "to_id", "label", "sort_order"]
        );
        assert_eq!(Group::table(), "grp");
        assert_eq!(<CompId as derepo::SqlTypeName>::SQL_TYPE, "text");
    }
}
