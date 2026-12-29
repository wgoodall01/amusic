//! Attributes: in what capacity a tag is said, or what a value means. The built-in ones are defined
//! here, because the app depends on what they mean. Each library has its own as well, in its `attr`
//! table, with slugs that begin with an underscore.

use crate::model::{Tag, Tagging};
use crate::text::sort_key;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const COMPOSER: &str = "composer";
/// Every library starts with it, but may delete it. Then the names of performances have no year.
pub const RECORDED: &str = "_recorded";

/// What can be said about something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Attr {
    /// Tells it apart from the others in its library, and never changes: `composer`. Those that aren't
    /// built in begin with an underscore: `_opus_no`.
    pub slug: String,
    /// For people: "Opus number".
    pub name: String,
    /// What it takes, which never changes either.
    pub kind: AttrKind,
    /// What it can be said about.
    pub applies_to: Vec<NodeKind>,
    /// Which kinds of tag it takes: `person`, `group`. Null for any.
    #[schema(required)]
    pub tag_kinds: Option<Vec<String>>,
    /// Whether something can have only one.
    pub single: bool,
    /// Whether a search looks in it.
    pub searchable: bool,
    /// Whether it also holds for what's inside, such as the tracks of an album. If it doesn't, nor does
    /// the tag in it.
    pub inheritable: bool,
    /// How to show the value, which goes where the `{}` is: "Op. {}". Null for the value alone.
    #[schema(required)]
    pub display_format: Option<String>,
    /// A link to show it as, with the value where the `{}` is.
    #[schema(required)]
    pub url_format: Option<String>,
    /// How to show it in a list. Null if lists don't.
    #[schema(required)]
    pub list_format: Option<ListFormat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ListFormat {
    /// The value, or the name of the tag, goes where the `{}` is.
    pub format: String,
    /// The lowest is first. Lists are in this order too, after what they're mainly sorted by.
    pub sort: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AttrKind {
    Tag,
    Text,
    Number,
    /// 1970, 1970-03 or 1970-03-26.
    Date,
}

/// Something that can have tags and values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Work,
    Rec,
    Tag,
}

impl NodeKind {
    /// What its ids begin with.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Work => "wrk",
            Self::Rec => "rec",
            Self::Tag => "tag",
        }
    }
}

/// Not in the library's own table.
pub fn is_builtin(slug: &str) -> bool {
    !slug.starts_with('_')
}

pub fn builtin() -> Vec<Attr> {
    // What MusicBrainz calls a recording is a single track
    let musicbrainz = |slug: &str, name: &str, on, path| Attr {
        slug: slug.into(),
        name: name.into(),
        kind: AttrKind::Text,
        applies_to: vec![on],
        tag_kinds: None,
        single: true,
        searchable: false,
        inheritable: false,
        display_format: None,
        url_format: Some(format!("https://musicbrainz.org/{path}/{{}}")),
        list_format: None,
    };
    vec![
        Attr {
            slug: COMPOSER.into(),
            name: "Composer".into(),
            kind: AttrKind::Tag,
            applies_to: vec![NodeKind::Work],
            tag_kinds: Some(vec!["person".into(), "group".into()]),
            single: false,
            searchable: true,
            inheritable: true,
            display_format: None,
            url_format: None,
            list_format: Some(ListFormat {
                format: "{}".into(),
                sort: 0,
            }),
        },
        musicbrainz("eid_mb_work", "MusicBrainz Work", NodeKind::Work, "work"),
        musicbrainz(
            "eid_mb_recording",
            "MusicBrainz Recording",
            NodeKind::Rec,
            "recording",
        ),
        musicbrainz(
            "eid_mb_release",
            "MusicBrainz Release",
            NodeKind::Rec,
            "release",
        ),
        musicbrainz(
            "eid_mb_artist",
            "MusicBrainz Artist",
            NodeKind::Tag,
            "artist",
        ),
    ]
}

/// Puts a value where the `{}` is.
fn fill(format: &str, value: &str) -> String {
    format.replacen("{}", value, 1)
}

/// All the attributes that a library has, with the built-in ones first.
pub struct Attrs(pub Vec<Attr>);

impl Attrs {
    pub fn get(&self, slug: &str) -> Option<&Attr> {
        self.0.iter().find(|attr| attr.slug == slug)
    }

    /// Whether what's said of something holds for what's inside it too.
    pub fn inherits(&self, tagging: &Tagging) -> bool {
        match (&tagging.attr, &tagging.tag) {
            (Some(slug), _) => self.get(slug).is_some_and(|attr| attr.inheritable),
            (None, tag) => tag.as_ref().is_some_and(|tag| tag.inheritable),
        }
    }

    /// Where it is among the others. Tags without one are last.
    pub fn position(&self, slug: Option<&str>) -> usize {
        let found = self.0.iter().position(|a| Some(a.slug.as_str()) == slug);
        found.unwrap_or(self.0.len())
    }

    /// Whether lists show it.
    pub fn in_lists(&self, slug: &str) -> bool {
        self.get(slug).is_some_and(|a| a.list_format.is_some())
    }

    /// What a search looks through: what's simply true, and what's said with a searchable attribute, as
    /// people see it.
    pub fn text(&self, taggings: &[Tagging]) -> String {
        let words = taggings.iter().filter_map(|tagging| {
            let attr = match &tagging.attr {
                Some(slug) => Some(self.get(slug).filter(|attr| attr.searchable)?),
                None => None,
            };
            if let Some(tag) = &tagging.tag {
                return Some(tag.name.clone());
            }
            let value = tagging.value.as_ref()?;
            let format = attr.and_then(|attr| attr.display_format.as_ref());
            Some(format.map_or(value.clone(), |format| fill(format, value)))
        });
        words.collect::<Vec<_>>().join(" ")
    }

    /// Sorts by what lists show, in the same order. What lacks something is last.
    pub fn sort_key(&self, on: NodeKind, taggings: &[Tagging]) -> String {
        let shown = self.0.iter().filter(|attr| attr.applies_to.contains(&on));
        let mut shown: Vec<_> = shown
            .filter_map(|attr| Some((attr.list_format.as_ref()?.sort, &attr.slug)))
            .collect();
        shown.sort_by_key(|(sort, _)| *sort);
        let mut key = String::new();
        for (_, slug) in shown {
            let said = taggings.iter().find(|t| t.attr.as_ref() == Some(slug));
            let said = said.and_then(|t| match &t.tag {
                Some(tag) => Some(tag_sort_key(tag)),
                None => t.value.as_deref().map(sort_key),
            });
            key += said.as_deref().unwrap_or("~");
            key += "\t";
        }
        key
    }
}

/// People by their last names.
pub fn tag_sort_key(tag: &Tag) -> String {
    sort_key(tag.sort_name.as_ref().unwrap_or(&tag.name))
}
