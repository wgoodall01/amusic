//! Who is asking, for as long as one request.

use crate::app::App;
use crate::error::{Error, Result};
use crate::model::{ApiKeyId, PermissionSet, SessionId, UserId};
use crate::service;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use std::fmt;
use std::sync::Arc;

/// A request from someone we know.
///
/// Every service and repo function takes one as its last argument, and the only way to get one is
/// to authenticate. So a function without one is Weird: anybody at all can get it to run, and it
/// has to be written with care.
pub struct Ctx {
    app: Arc<App>,
    caller: Caller,
}

/// What a session token or an API key turned out to stand for.
pub struct Caller {
    pub principal: Principal,
    pub session_id: Option<SessionId>,
    /// Everything they may do, counting what admin implies and the limits of a key's owner.
    pub permission: PermissionSet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Principal {
    User(UserId),
    ApiKey(ApiKeyId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Admin,
    Read,
    Write,
    Play,
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Admin => "admin",
            Self::Read => "read",
            Self::Write => "write",
            Self::Play => "play",
        })
    }
}

impl Ctx {
    /// Authenticates a request by its `Authorization: Bearer`, which is a session token or an API
    /// key. Both are looked up every time, so that a change takes effect at once.
    pub async fn from_request(app: Arc<App>, request: &Parts) -> Result<Self> {
        let header = request.headers.get(AUTHORIZATION);
        let (_, token) = header
            .and_then(|value| value.to_str().ok()?.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .ok_or(Error::NotLoggedIn)?;
        let token = token.trim();
        let caller = if token.starts_with(service::api_key::PREFIX) {
            service::api_key::authenticate(token, &app).await?
        } else {
            service::session::authenticate(token, &app).await?
        };
        Ok(Self { app, caller })
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    pub fn principal(&self) -> Principal {
        self.caller.principal
    }

    /// None for an API key.
    pub fn session_id(&self) -> Option<SessionId> {
        self.caller.session_id
    }

    /// Everything the caller may do.
    pub fn permission(&self) -> PermissionSet {
        self.caller.permission
    }

    /// Whether the caller has all of these.
    pub async fn has_permission(&self, permissions: &[Permission]) -> bool {
        permissions.iter().all(|p| self.caller.permission.has(*p))
    }

    /// Fails unless the caller has all of these.
    pub async fn require_permission(&self, permissions: &[Permission]) -> Result<()> {
        for permission in permissions {
            if !self.has_permission(&[*permission]).await {
                return Err(Error::Forbidden(*permission));
            }
        }
        Ok(())
    }

    /// The user, if they logged in themselves. An API key isn't its owner: it may do less.
    pub fn require_user(&self) -> Result<UserId> {
        match self.caller.principal {
            Principal::User(id) => Ok(id),
            Principal::ApiKey(_) => Err(Error::NotForApiKeys),
        }
    }
}

#[cfg(test)]
impl Ctx {
    /// An admin, who isn't in the database.
    pub fn test(app: &Arc<App>) -> Self {
        Self::test_as(app, Principal::User(UserId::new()), PermissionSet::ADMIN)
    }

    pub fn test_as(app: &Arc<App>, principal: Principal, permission: PermissionSet) -> Self {
        let app = app.clone();
        let caller = Caller {
            principal,
            session_id: None,
            permission,
        };
        Self { app, caller }
    }
}
