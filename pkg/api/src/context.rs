//! Who is asking, for as long as one request.

use crate::app::App;
use crate::db::{AppReadTxn, AppWriteTxn, LibReadTxn, LibWriteTxn};
use crate::error::{Error, Result};
use crate::model::{ApiKeyId, LibraryId, PermissionSet, SessionId, UserId};
use crate::service;
use axum::extract::ConnectInfo;
use axum::http::header::{AUTHORIZATION, HeaderName, USER_AGENT};
use axum::http::request::Parts;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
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

/// Where a request comes from, as far as we can tell. It's only to show to people: it's easy to fake.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Client {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

impl Client {
    pub fn from_request(request: &Parts) -> Self {
        let header = |name| Some(request.headers.get(name)?.to_str().ok()?.trim());
        // The proxy in front of us adds itself to the end, or replaces what was there
        let forwarded = header(HeaderName::from_static("x-forwarded-for"))
            .and_then(|ips| ips.rsplit(',').next()?.trim().parse::<IpAddr>().ok());
        let peer = request.extensions.get::<ConnectInfo<SocketAddr>>();
        let ip = forwarded.or_else(|| Some(peer?.0.ip()));
        Self {
            ip: ip.map(|ip| ip.to_canonical().to_string()),
            user_agent: header(USER_AGENT).map(|agent| agent.chars().take(500).collect()),
        }
    }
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
            service::session::authenticate(token, Client::from_request(request), &app).await?
        };
        Ok(Self { app, caller })
    }

    /// Puts who is asking in the request's span, so that it's in everything logged there. Only once
    /// for each request.
    pub fn log_who(&self) {
        let span = tracing::Span::current();
        match self.caller.principal {
            Principal::User(id) => span.record("user_id", id.to_string()),
            Principal::ApiKey(id) => span.record("api_key_id", id.to_string()),
        };
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    /// Begins a transaction that reads `amusic.db`. There can be any number at once.
    pub async fn read_app(&self) -> Result<AppReadTxn> {
        self.app.weird_read_app().await
    }

    /// Begins a transaction that writes to `amusic.db`, once nobody else is. Dropping it undoes
    /// everything, unless there was a `commit`. Everybody else waits to write meanwhile, so don't do
    /// anything slow.
    ///
    /// It comes with a `Ctx` to use until then, which can't begin another:
    ///
    /// ```
    /// # async fn example(ctx: &mut api::context::Ctx) -> api::error::Result<()> {
    /// let (txn, ctx) = ctx.write_app().await?;
    /// ctx.read_app().await?; // Fine, but it doesn't see what txn has written
    /// txn.commit().await
    /// # }
    /// ```
    /// ```compile_fail,E0596
    /// # async fn example(ctx: &mut api::context::Ctx) -> api::error::Result<()> {
    /// let (txn, ctx) = ctx.write_app().await?;
    /// ctx.write_app().await?;
    /// txn.commit().await
    /// # }
    /// ```
    /// ```compile_fail,E0499
    /// # async fn example(ctx: &mut api::context::Ctx) -> api::error::Result<()> {
    /// let _txn = ctx.write_app().await?.0;
    /// ctx.write_app().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn write_app(&mut self) -> Result<(AppWriteTxn<'_>, &Ctx)> {
        let this = &*self;
        Ok((this.app.weird_write_app().await?, this))
    }

    /// Begins a transaction that reads a library, like `read_app`.
    pub async fn read_library(&self, id: LibraryId) -> Result<LibReadTxn> {
        self.app.weird_read_library(id).await
    }

    /// Begins a transaction that writes to a library, like `write_app`. There can't be another
    /// meanwhile, not even in `amusic.db`: two files can't be changed as one.
    pub async fn write_library(&mut self, id: LibraryId) -> Result<(LibWriteTxn<'_>, &Ctx)> {
        let this = &*self;
        Ok((this.app.libraries.get(id)?.write().await?, this))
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
