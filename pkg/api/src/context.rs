//! Who is asking, for as long as one request.

use crate::app::App;
use crate::db::{AppReadTxn, AppWriteTxn, LibReadTxn, LibWriteTxn};
use crate::error::{Error, Result};
use crate::model::{ApiKeyId, LibraryId, PermissionSet, SessionId, UserId};
use crate::service;
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::http::header::AUTHORIZATION;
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
    /// The whole address they asked for, as they know it.
    pub url: String,
}

impl Client {
    /// `http_server.rs` does this once for each request, and leaves it in the request's extensions.
    /// `trust_proxy` is the setting `api.trust_proxy_headers`.
    pub fn of<T>(request: &Request<T>, trust_proxy: bool) -> Self {
        let all = |name: &'static str| {
            let values = request.headers().get_all(name).into_iter();
            values
                .filter(move |_| trust_proxy || !name.starts_with("x-forwarded-"))
                .filter_map(|value| value.to_str().ok())
        };
        // With more than one proxy, what the first one was asked for comes first
        let first = |name| Some(all(name).next()?.split(',').next()?.trim());
        let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
        let forwarded = all("x-forwarded-for").flat_map(|ips| ips.split(','));
        let hops = forwarded.filter_map(|ip| {
            let ip = ip.trim();
            let ip = ip
                .parse()
                .or_else(|_| ip.parse().map(|both: SocketAddr| both.ip()));
            ip.ok()
        });
        let hops: Vec<IpAddr> = hops.chain(peer.map(|peer| peer.0.ip())).collect();

        let scheme = first("x-forwarded-proto").unwrap_or("http");
        let host = first("x-forwarded-host").or_else(|| first("host"));
        let host = host.or(request.uri().authority().map(|host| host.as_str()));
        let path = request
            .uri()
            .path_and_query()
            .map_or("/", |path| path.as_str());
        Self {
            ip: farthest(&hops).map(|ip| ip.to_string()),
            user_agent: all("user-agent")
                .next()
                .map(|agent| agent.chars().take(500).collect()),
            url: host.map_or(path.into(), |host| format!("{scheme}://{host}{path}")),
        }
    }
}

/// Who began a request that came through these addresses, in order. Each proxy says who asked it, but whoever
/// is before the first one can say anything. So from the end, it's the first that isn't on our own network,
/// where the proxies are. If they all are, it's the one at the beginning.
fn farthest(hops: &[IpAddr]) -> Option<IpAddr> {
    let hops = hops.iter().map(IpAddr::to_canonical);
    hops.clone()
        .rfind(|ip| !is_near(ip))
        .or(hops.clone().next())
}

fn is_near(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            // The last is for carriers, and VPNs such as Tailscale
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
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
            let client = request.extensions.get::<Client>().cloned();
            service::session::authenticate(token, client.unwrap_or_default(), &app).await?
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

#[cfg(test)]
mod tests {
    use super::*;

    fn client(headers: &[(&str, &str)], peer: &str, trust: bool) -> (String, String) {
        let mut request = Request::get("/api/v1/work?q=a%20b");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut request = request.body(()).unwrap();
        let peer = SocketAddr::new(peer.parse().unwrap(), 5000);
        request.extensions_mut().insert(ConnectInfo(peer));
        let client = Client::of(&request, trust);
        (client.ip.unwrap(), client.url)
    }

    #[test]
    fn a_proxy_says_who_asks() {
        for (forwarded, peer, ip) in [
            // Nobody in between, and Caddy in the container
            ("", "192.168.1.5", "192.168.1.5"),
            ("192.168.1.5", "127.0.0.1", "192.168.1.5"),
            ("100.101.102.103", "::1", "100.101.102.103"),
            // The NAS in front of that, for somebody at home and somebody who isn't
            ("192.168.1.5, 192.168.1.2", "127.0.0.1", "192.168.1.5"),
            ("203.0.113.9, 192.168.1.2", "127.0.0.1", "203.0.113.9"),
            ("[2001:db8::1]:4711, 172.17.0.1", "127.0.0.1", "2001:db8::1"),
            // They can say what they like about where they are
            (
                "10.0.0.1, 198.51.100.7, 203.0.113.9",
                "127.0.0.1",
                "203.0.113.9",
            ),
            ("192.168.1.5", "203.0.113.9", "203.0.113.9"),
            ("unknown, ::ffff:192.168.1.5", "127.0.0.1", "192.168.1.5"),
        ] {
            let found = client(&[("x-forwarded-for", forwarded)], peer, true);
            assert_eq!(found.0, ip, "{forwarded} {peer}");
            let found = client(&[("x-forwarded-for", forwarded)], peer, false);
            assert_eq!(found.0, peer);
        }
    }

    #[test]
    fn the_url_is_the_one_they_asked_for() {
        let headers = [
            ("host", "127.0.0.1:8000"),
            ("x-forwarded-proto", "https, http"),
            ("x-forwarded-host", "music.example.com"),
        ];
        let url = |headers, trust| client(headers, "127.0.0.1", trust).1;
        assert_eq!(
            url(&headers, true),
            "https://music.example.com/api/v1/work?q=a%20b"
        );
        assert_eq!(
            url(&headers, false),
            "http://127.0.0.1:8000/api/v1/work?q=a%20b"
        );
        assert_eq!(
            url(&headers[..1], true),
            "http://127.0.0.1:8000/api/v1/work?q=a%20b"
        );
    }
}
