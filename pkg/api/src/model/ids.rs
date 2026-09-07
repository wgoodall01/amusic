//! Prefixed ids. Every thing has a typed id (`cmp_…`, `rec_…`), stored as text so the
//! prefix is visible in the database. [`NodeId`] is the polymorphic id used where a
//! column may point at any kind of thing (links, taggings, attributes, handles).

use std::fmt;
use std::str::FromStr;

use derepo::{IntoSqlValue, SqlTypeName, SqlValue};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa::openapi::schema::{ObjectBuilder, Type};
use utoipa::openapi::{RefOr, Schema};

fn id_schema(tag: &str, what: &str) -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .description(Some(format!(
            "Id of a {what}: `{tag}_` followed by 26 base32 characters."
        )))
        .pattern(Some(format!("^{tag}_[0-9a-hjkmnp-tv-z]{{26}}$")))
        .examples([serde_json::json!(format!(
            "{tag}_01j5kq8x4v3nz9c0h2m6p7r8s0"
        ))])
        .into()
}

macro_rules! ids {
    ($( $name:ident => $model:literal, $tag:literal, $what:literal; )*) => {
        $(
            #[doc = concat!("Id of a ", $what, " (`", $tag, "_…`).")]
            #[derive(derepo::Id)]
            #[derepo(for = $model, tag = $tag)]
            pub struct $name(uuid::Uuid);

            impl utoipa::PartialSchema for $name {
                fn schema() -> RefOr<Schema> {
                    id_schema($tag, $what)
                }
            }
            impl ToSchema for $name {}
        )*
    };
}

ids! {
    CompId => "Comp", "cmp", "comp";
    RecId => "Rec", "rec", "rec";
    SpanId => "Span", "spn", "span";
    MediaId => "Media", "med", "media file";
    PersonId => "Person", "psn", "person";
    GroupId => "Group", "grp", "group";
    TagId => "Tag", "tag", "tag";
    LinkId => "Link", "lnk", "link";
    HandleId => "Handle", "hdl", "handle";
    TaggingId => "Tagging", "tgg", "tagging";
    TagImplicationId => "TagImplication", "imp", "tag implication";
    AttributeId => "Attribute", "att", "attribute";
}

/// The kinds of thing. Each has its own table; `node_v` unions them.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Comp,
    Rec,
    Span,
    Media,
    Person,
    Group,
    Tag,
}

impl NodeKind {
    pub const ALL: [NodeKind; 7] = [
        NodeKind::Comp,
        NodeKind::Rec,
        NodeKind::Span,
        NodeKind::Media,
        NodeKind::Person,
        NodeKind::Group,
        NodeKind::Tag,
    ];

    /// The name used in the API, in `node_v.kind`, and in search's `kind` parameter.
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Comp => "comp",
            NodeKind::Rec => "rec",
            NodeKind::Span => "span",
            NodeKind::Media => "media",
            NodeKind::Person => "person",
            NodeKind::Group => "group",
            NodeKind::Tag => "tag",
        }
    }

    /// The SQL table holding this kind.
    pub fn table(self) -> &'static str {
        match self {
            NodeKind::Group => "grp",
            other => other.as_str(),
        }
    }

    /// The id prefix for this kind.
    pub fn tag(self) -> &'static str {
        match self {
            NodeKind::Comp => "cmp",
            NodeKind::Rec => "rec",
            NodeKind::Span => "spn",
            NodeKind::Media => "med",
            NodeKind::Person => "psn",
            NodeKind::Group => "grp",
            NodeKind::Tag => "tag",
        }
    }
}

impl fmt::Display for NodeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for NodeKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        NodeKind::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .ok_or_else(|| {
                format!(
                    "unknown kind `{s}`; expected one of comp, rec, span, media, person, group, tag"
                )
            })
    }
}

/// The id of a thing of any kind. Serialises as the prefixed string; the prefix says
/// which kind it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NodeId {
    Comp(CompId),
    Rec(RecId),
    Span(SpanId),
    Media(MediaId),
    Person(PersonId),
    Group(GroupId),
    Tag(TagId),
}

impl NodeId {
    pub fn kind(self) -> NodeKind {
        match self {
            NodeId::Comp(_) => NodeKind::Comp,
            NodeId::Rec(_) => NodeKind::Rec,
            NodeId::Span(_) => NodeKind::Span,
            NodeId::Media(_) => NodeKind::Media,
            NodeId::Person(_) => NodeKind::Person,
            NodeId::Group(_) => NodeKind::Group,
            NodeId::Tag(_) => NodeKind::Tag,
        }
    }

    pub fn as_comp(self) -> Option<CompId> {
        if let NodeId::Comp(id) = self {
            Some(id)
        } else {
            None
        }
    }
    pub fn as_rec(self) -> Option<RecId> {
        if let NodeId::Rec(id) = self {
            Some(id)
        } else {
            None
        }
    }
    pub fn as_tag(self) -> Option<TagId> {
        if let NodeId::Tag(id) = self {
            Some(id)
        } else {
            None
        }
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeId::Comp(id) => fmt::Display::fmt(id, f),
            NodeId::Rec(id) => fmt::Display::fmt(id, f),
            NodeId::Span(id) => fmt::Display::fmt(id, f),
            NodeId::Media(id) => fmt::Display::fmt(id, f),
            NodeId::Person(id) => fmt::Display::fmt(id, f),
            NodeId::Group(id) => fmt::Display::fmt(id, f),
            NodeId::Tag(id) => fmt::Display::fmt(id, f),
        }
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for NodeId {
    type Err = derepo::ParseIdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (tag, _) = s.split_once('_').unwrap_or((s, ""));
        Ok(match tag {
            "cmp" => NodeId::Comp(s.parse()?),
            "rec" => NodeId::Rec(s.parse()?),
            "spn" => NodeId::Span(s.parse()?),
            "med" => NodeId::Media(s.parse()?),
            "psn" => NodeId::Person(s.parse()?),
            "grp" => NodeId::Group(s.parse()?),
            "tag" => NodeId::Tag(s.parse()?),
            _ => {
                return Err(derepo::ParseIdError::WrongTag {
                    expected: "cmp|rec|spn|med|psn|grp|tag".into(),
                    found: s.to_owned(),
                });
            }
        })
    }
}

impl Serialize for NodeId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for NodeId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

impl IntoSqlValue for NodeId {
    fn into_sql_value(self) -> SqlValue {
        SqlValue::Text(self.to_string())
    }
}
impl IntoSqlValue for &NodeId {
    fn into_sql_value(self) -> SqlValue {
        SqlValue::Text(self.to_string())
    }
}
impl SqlTypeName for NodeId {
    const SQL_TYPE: &'static str = "text";
}

impl utoipa::PartialSchema for NodeId {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .description(Some(
                "Id of a thing of any kind. The prefix says which: `cmp_` comp, `rec_` rec, `spn_` span, `med_` media, `psn_` person, `grp_` group, `tag_` tag.",
            ))
            .examples([serde_json::json!("cmp_01j5kq8x4v3nz9c0h2m6p7r8s0")])
            .into()
    }
}
impl ToSchema for NodeId {}

macro_rules! node_id_from {
    ($($variant:ident($ty:ident)),* $(,)?) => {
        $(
            impl From<$ty> for NodeId {
                fn from(id: $ty) -> Self { NodeId::$variant(id) }
            }
        )*
    };
}
node_id_from!(
    Comp(CompId),
    Rec(RecId),
    Span(SpanId),
    Media(MediaId),
    Person(PersonId),
    Group(GroupId),
    Tag(TagId)
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_tagged_and_round_trip() {
        let id = CompId::new();
        let s = id.to_string();
        assert!(s.starts_with("cmp_"), "{s}");
        assert_eq!(s.len(), 4 + 26);
        assert_eq!(s.parse::<CompId>().unwrap(), id);
        assert!(s.parse::<RecId>().is_err());
        assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{s}\""));
    }

    #[test]
    fn node_id_dispatches_on_prefix() {
        let tag = TagId::new();
        let node: NodeId = tag.to_string().parse().unwrap();
        assert_eq!(node, NodeId::Tag(tag));
        assert_eq!(node.kind(), NodeKind::Tag);
        assert_eq!(node.to_string(), tag.to_string());
        assert!("xyz_00000000000000000000000000".parse::<NodeId>().is_err());
        assert!("mahler".parse::<NodeId>().is_err());
        let json = serde_json::to_string(&node).unwrap();
        let back: NodeId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, node);
    }

    #[test]
    fn node_kind_names() {
        assert_eq!("group".parse::<NodeKind>().unwrap(), NodeKind::Group);
        assert_eq!(NodeKind::Group.table(), "grp");
        assert_eq!(NodeKind::Comp.table(), "comp");
        assert!("album".parse::<NodeKind>().is_err());
    }
}
