//! The tables of `amusic.db` and of a library. What they mean is in `migrations/`.

use crate::context::Permission;
use crate::media_file;
use chrono::{DateTime, Utc};
use derepo::{Columns, Id, Model};
use serde::{Deserialize, Serialize};
use utoipa::openapi::schema::{ObjectBuilder, Type};
use utoipa::openapi::{RefOr, Schema};
use utoipa::{PartialSchema, ToSchema};
use uuid::Uuid;

macro_rules! ids {
    ($($name:ident, $model:literal, $tag:literal;)*) => {$(
        #[derive(Id)]
        #[derepo(for = $model, tag = $tag)]
        pub struct $name(Uuid);

        impl PartialSchema for $name {
            fn schema() -> RefOr<Schema> {
                ObjectBuilder::new()
                    .schema_type(Type::String)
                    .examples([concat!($tag, "_01j5kq8x4v3nz9c0h2m6p7r8s0")])
                    .into()
            }
        }
        impl ToSchema for $name {}
    )*};
}

ids! {
    UserId, "User", "usr";
    SessionId, "Session", "ses";
    ApiKeyId, "ApiKey", "api";
    LibraryId, "Library", "lib";
    WorkId, "Work", "wrk";
    RecId, "Rec", "rec";
    TagId, "Tag", "tag";
}

#[derive(Debug, Clone, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "user")]
pub struct User {
    #[derepo(pk)]
    pub id: UserId,
    pub name: String,
    pub email: String,
    #[derepo(is = "text")]
    pub state: UserState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserState {
    /// They have yet to choose a password.
    Invited,
    Active,
    /// They can't do anything, and neither can their API keys.
    Disabled,
}

#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "user_password")]
pub struct UserPassword {
    #[derepo(pk)]
    pub user_id: UserId,
    pub bcrypt_hash: String,
    pub set_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "user_pin")]
pub struct UserPin {
    #[derepo(pk)]
    pub user_id: UserId,
    /// None if they chose to have no PIN.
    pub bcrypt_hash: Option<String>,
    pub length: u32,
}

/// Someone to log in as, on the home screen.
#[derive(Debug, Serialize, ToSchema)]
pub struct Profile {
    pub user_id: UserId,
    pub name: String,
    /// 0 if they have no PIN, so that a click is enough. Null if they have yet to choose, which takes
    /// their password.
    #[schema(required)]
    pub pin_length: Option<u32>,
}

/// A link for choosing a password without knowing the old one. A user has one at most.
#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "password_reset")]
pub struct PasswordReset {
    #[derepo(pk)]
    pub user_id: UserId,
    #[derepo(is = "text")]
    pub kind: ResetKind,
    pub token: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// It only changes how the link's page looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResetKind {
    Invite,
    Reset,
}

#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "session")]
pub struct Session {
    #[derepo(pk)]
    pub id: SessionId,
    pub token: String,
    pub user_id: UserId,
    pub created_at: DateTime<Utc>,
    /// To the minute.
    pub last_used_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Where it was last used from.
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "api_key")]
pub struct ApiKey {
    #[derepo(pk)]
    pub id: ApiKeyId,
    pub api_key: String,
    pub name: String,
    pub owner: Option<UserId>,
}

/// What someone may do, in every library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Columns, ToSchema)]
#[schema(as = Permission)]
pub struct PermissionSet {
    /// Manage users, API keys, libraries and settings. Implies all the others.
    pub admin: bool,
    /// See what's in a library.
    pub read: bool,
    /// Change what's in a library.
    pub write: bool,
    /// Play music.
    pub play: bool,
}

impl PermissionSet {
    pub const ADMIN: Self = Self {
        admin: true,
        read: true,
        write: true,
        play: true,
    };

    pub fn has(self, permission: Permission) -> bool {
        self.admin
            || match permission {
                Permission::Admin => false,
                Permission::Read => self.read,
                Permission::Write => self.write,
                Permission::Play => self.play,
            }
    }

    /// With everything that admin implies.
    pub fn implied(self) -> Self {
        if self.admin { Self::ADMIN } else { self }
    }

    /// What both of them have.
    pub fn and(self, other: Self) -> Self {
        let (a, b) = (self.implied(), other.implied());
        Self {
            admin: a.admin && b.admin,
            read: a.read && b.read,
            write: a.write && b.write,
            play: a.play && b.play,
        }
    }
}

#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "permission")]
pub struct PrincipalPermission {
    /// The id of a user or an API key.
    #[derepo(pk)]
    pub principal: String,
    #[serde(flatten)]
    pub permission: PermissionSet,
}

/// A row of the config table. `config.rs` knows what the values mean.
#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "config")]
pub struct ConfigRow {
    #[derepo(pk)]
    pub id: String,
    #[derepo(is = "jsonb")]
    pub value: serde_json::Value,
}

/// What this server knows about a library, in `amusic.db`.
#[derive(Debug, Clone, Serialize, Deserialize, Model)]
#[derepo(table = "library")]
pub struct ServerLibrary {
    #[derepo(pk)]
    pub id: LibraryId,
    /// The folder with its music, which its tracks' paths start from, inside the server's media root.
    /// Empty for the root itself. None while we don't know, and nothing plays until then.
    pub media_root_subpath: Option<String>,
}

impl ServerLibrary {
    /// Where a track is, from the media root. None while we don't know.
    pub fn path_from_root(&self, track: &str) -> Option<String> {
        let folder = self.media_root_subpath.as_deref()?;
        Some(media_file::join(folder, track))
    }
}

/// What a library says about itself. Its id is the name of its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Columns, ToSchema)]
pub struct Library {
    pub name: String,
    pub created_at: DateTime<Utc>,
    /// The library that this began as a copy of. It may be gone.
    #[schema(required)]
    pub forked_from: Option<LibraryId>,
}

/// A piece of music, or a part of one.
#[derive(Debug, Clone, Serialize, Deserialize, Model)]
#[derepo(table = "work")]
pub struct Work {
    #[derepo(pk)]
    pub id: WorkId,
    pub parent_id: Option<WorkId>,
    pub position: Option<i64>,
    pub name: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "tag")]
pub struct Tag {
    #[derepo(pk)]
    pub id: TagId,
    /// What it is: `person`, `group`, `genre`, `type`, `period`, `key` or `instrument`. Null for all
    /// the rest, such as "Christmas".
    #[schema(required)]
    pub kind: Option<String>,
    /// In title case: "String Quartet". But people and groups are written as they write themselves.
    pub name: String,
    /// "Mahler, Gustav"
    #[schema(required)]
    pub sort_name: Option<String>,
    /// Whether it also holds for what's inside, when it's said without an attribute.
    pub inheritable: bool,
    #[schema(required)]
    pub notes: Option<String>,
}

/// Every kind of tag there is.
pub const TAG_KINDS: [&str; 8] = [
    "person",
    "group",
    "genre",
    "type",
    "period",
    "key",
    "instrument",
    VARIANT,
];

/// The kind of tag that says how a recording differs from the usual one of a work: Live, Remix, Cover.
pub const VARIANT: &str = "variant";

/// Something said about a work, a rec, or anything else that takes tags. It has a tag or a value.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Tagging {
    /// The slug of an attribute, which says in what capacity, or what the value means: `composer`,
    /// `_opus_no`. Null if the tag is simply true of it.
    #[schema(required)]
    pub attr: Option<String>,
    #[schema(required)]
    pub tag: Option<Tag>,
    #[schema(required)]
    pub value: Option<String>,
    #[schema(required)]
    pub note: Option<String>,
}

/// What a tag is used on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TagUseOn {
    Work,
    Rec,
}

/// Something to play, all of it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Playable {
    /// An album, a part of one, or a track.
    Rec { rec_id: RecId },
    /// A work, or a part of one. The longest performance of it, unless you choose another by the
    /// recording it's in.
    Work {
        work_id: WorkId,
        rec_id: Option<RecId>,
    },
    /// Everything with this tag, or one that implies it: first the works, each in its longest
    /// performance, and then the recordings. Both in the order of lists, and no track twice.
    Tag {
        tag_id: TagId,
        /// Only what has it with this attribute, by its slug: `composer`. Empty for what has it
        /// without one.
        attr: Option<String>,
        /// Only the works, or only the recordings.
        on: Option<TagUseOn>,
    },
}
