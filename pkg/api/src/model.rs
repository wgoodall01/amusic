//! The tables of `amusic.db` and of a library. What they mean is in `migrations/`.

use crate::context::Permission;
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Model, ToSchema)]
#[derepo(table = "user")]
pub struct User {
    #[derepo(pk)]
    pub id: UserId,
    pub name: String,
    pub email: String,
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
#[derepo(table = "session")]
pub struct Session {
    #[derepo(pk)]
    pub id: SessionId,
    pub token: String,
    pub user_id: UserId,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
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
    /// Manage users, API keys and settings. Implies all the others.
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

/// A row of the config table.
#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "config")]
pub struct Setting {
    #[derepo(pk)]
    pub id: String,
    #[derepo(is = "jsonb")]
    pub value: serde_json::Value,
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
