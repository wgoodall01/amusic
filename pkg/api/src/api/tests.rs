use crate::app::App;
use crate::args::Args;
use crate::http_server;
use crate::log::LogBuffer;
use crate::sonos::fake::House;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse";
const NONE: [bool; 4] = [false; 4];
const READ: [bool; 4] = [false, true, false, false];
const ALL: [bool; 4] = [true; 4];

struct Server {
    router: Router,
    app: Arc<App>,
    _dir: tempfile::TempDir,
}

fn permission([admin, read, write, play]: [bool; 4]) -> Value {
    json!({"admin": admin, "read": read, "write": write, "play": play})
}

fn url(path: &str) -> String {
    let folder = if path.starts_with("/auth") { "" } else { "/v1" };
    format!("/api{folder}{path}")
}

impl Server {
    async fn new() -> Self {
        let (app, dir) = App::test().await;
        Self {
            router: http_server::build_server(app.clone()),
            app,
            _dir: dir,
        }
    }

    /// With an admin, and the admin's token.
    async fn with_admin() -> (Self, String) {
        let server = Self::new().await;
        let body = json!({"name": "Ada", "email": "ada@example.com", "password": PASSWORD});
        let session = server.ok("POST", "/auth/first_time_setup", "", body).await;
        (server, session["token"].as_str().unwrap().to_string())
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(url(path));
        if !token.is_empty() {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = if body.is_null() {
            Body::empty()
        } else {
            request = request.header("content-type", "application/json");
            Body::from(body.to_string())
        };
        let request = request.body(body).unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).expect("every body is JSON")
        };
        (status, body)
    }

    async fn ok(&self, method: &str, path: &str, token: &str, body: Value) -> Value {
        let (status, body) = self.call(method, path, token, body).await;
        assert!(status.is_success(), "{method} {path}: {status} {body}");
        body
    }

    async fn fails(&self, code: u16, method: &str, path: &str, token: &str, body: Value) {
        let (status, body) = self.call(method, path, token, body).await;
        assert_eq!(status, code, "{method} {path}: {body}");
        assert!(body["error"].is_string(), "{method} {path}: {body}");
    }

    async fn add_user(&self, admin: &str, name: &str, allowed: [bool; 4]) -> (String, String) {
        let email = format!("{name}@example.com");
        let body = json!({"name": name, "email": email, "password": PASSWORD, "permission": permission(allowed)});
        let user = self.ok("POST", "/admin/user", admin, body).await;
        (
            user["id"].as_str().unwrap().into(),
            self.login(&email, PASSWORD).await,
        )
    }

    async fn login(&self, email: &str, password: &str) -> String {
        let body = json!({"email": email, "password": password});
        let session = self.ok("POST", "/auth/session", "", body).await;
        session["token"].as_str().unwrap().into()
    }

    /// Returns the key's id and the key.
    async fn add_key(
        &self,
        token: &str,
        owner: Option<&str>,
        allowed: [bool; 4],
    ) -> (String, String) {
        let body = json!({"name": "key", "owner": owner, "permission": permission(allowed)});
        let key = self.ok("POST", "/admin/api_key", token, body).await;
        let secret = key["secret"].as_str().unwrap();
        (key["api_key"]["id"].as_str().unwrap().into(), secret.into())
    }

    async fn allowed(&self, token: &str) -> Value {
        self.ok("GET", "/me", token, Value::Null).await["permission"].clone()
    }

    async fn sql(&self, sql: &'static str) -> i64 {
        let txn = self.app.weird_read_app().await.unwrap();
        let count = txn.call(move |conn| conn.query_row(sql, [], |row| row.get(0)));
        count.await.unwrap()
    }

    async fn run(&self, sql: &'static str) {
        let txn = self.app.weird_write_app().await.unwrap();
        txn.call(move |conn| conn.execute_batch(sql)).await.unwrap();
        txn.commit().await.unwrap();
    }
}

#[tokio::test]
async fn health_checks_the_folders() {
    let server = Server::new().await;
    let health = server.ok("GET", "/health", "", Value::Null).await;
    assert_eq!(health["status"], "healthy");

    let dir = tempfile::tempdir().unwrap();
    let args = Args {
        media_root: "/nowhere".into(),
        ..Args::test(dir.path())
    };
    let app = App::new(args, LogBuffer::default()).await.unwrap();
    let router = http_server::build_server(app.clone());
    let server = Server {
        router,
        app,
        _dir: dir,
    };
    let (status, body) = server.call("GET", "/health", "", Value::Null).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        json!({"status": "unhealthy", "app_dir": "healthy", "media_root": "unhealthy"})
    );
}

#[tokio::test]
async fn the_database_opens_again_but_not_if_it_is_newer() {
    let (server, token) = Server::with_admin().await;
    let args = server.app.args.clone();
    let again = App::new(args.clone(), LogBuffer::default()).await.unwrap();
    let router = http_server::build_server(again.clone());
    let again = Server {
        router,
        app: again,
        _dir: tempfile::tempdir().unwrap(),
    };
    assert_eq!(again.allowed(&token).await, permission(ALL));

    server.run("PRAGMA user_version = 999").await;
    let error = App::new(args, LogBuffer::default()).await.err().unwrap();
    assert!(format!("{error:#}").contains("newer version"), "{error:#}");
}

/// Whatever is added to the API has to ask for a login, unless the spec says it's public.
#[test]
fn names_are_in_snake_case() {
    /// All the names in the spec: paths, parameters, fields, and values of enums.
    fn names<'a>(spec: &'a Value, found: &mut Vec<&'a str>) {
        match spec {
            Value::Object(all) => {
                for (key, value) in all {
                    match (key.as_str(), value) {
                        ("paths" | "properties", Value::Object(named)) => {
                            found.extend(named.keys().map(String::as_str));
                        }
                        ("parameters", Value::Array(all)) => {
                            found.extend(all.iter().filter_map(|one| one["name"].as_str()));
                        }
                        ("enum", Value::Array(values)) => {
                            found.extend(values.iter().filter_map(Value::as_str));
                        }
                        _ => {}
                    }
                    names(value, found);
                }
            }
            Value::Array(all) => all.iter().for_each(|one| names(one, found)),
            _ => {}
        }
    }
    let spec = serde_json::to_value(http_server::openapi()).unwrap();
    let mut found = Vec::new();
    names(&spec, &mut found);
    for name in [
        "/api/v1/admin/api_key/{id}",
        "cursor",
        "created_at",
        "same_protocol",
    ] {
        assert!(found.contains(&name), "{name}");
    }
    found.retain(|name| name.contains(|c: char| c == '-' || c.is_uppercase()));
    assert!(found.is_empty(), "{found:?}");
}

/// Each `operation_id` starts with its path, so that a sorted list keeps what belongs together together.
#[test]
fn operations_are_named_after_their_paths() {
    let spec = serde_json::to_value(http_server::openapi()).unwrap();
    for (path, methods) in spec["paths"].as_object().unwrap() {
        let named: Vec<&str> = path
            .split('/')
            .filter(|part| !matches!(*part, "" | "api" | "v1") && !part.starts_with('{'))
            .collect();
        let start = named.join("_");
        for operation in methods.as_object().unwrap().values() {
            let id = operation["operationId"].as_str().unwrap();
            let rest = id.strip_prefix(&start);
            assert!(
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('_')),
                "{id} has to start with {start}"
            );
            assert!(!id.contains(|c: char| c == '-' || c.is_uppercase()), "{id}");
        }
    }
}

#[tokio::test]
async fn everything_needs_a_login_unless_it_says_otherwise() {
    let server = Server::new().await;
    let spec = serde_json::to_value(http_server::openapi()).unwrap();
    let mut public = Vec::new();
    for (path, methods) in spec["paths"].as_object().unwrap() {
        for (method, operation) in methods.as_object().unwrap() {
            if operation["security"] == json!([{}]) {
                public.push(operation["operationId"].as_str().unwrap().to_string());
                continue;
            }
            let path = path.strip_prefix("/api").unwrap();
            let path = path.strip_prefix("/v1").unwrap_or(path);
            for token in ["", "nonsense", "am_sk_nonsense", "am_ss_nonsense"] {
                server
                    .fails(401, &method.to_uppercase(), path, token, Value::Null)
                    .await;
            }
        }
    }
    public.sort();
    let expected = [
        "auth_first_time_setup",
        "auth_metadata_get",
        "auth_password_reset_complete",
        "auth_password_reset_get",
        "auth_profile_session_create",
        "auth_session_create",
        "health_get",
        "media_get",
        "version_get",
    ];
    assert_eq!(public, expected);
    let (status, _) = server.call("GET", "/nope", "", Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn first_time_setup_works_once() {
    let server = Server::new().await;
    const PATH: &str = "/auth/first_time_setup";
    let body =
        |password: &str| json!({"name": "Ada", "email": "ada@example.com", "password": password});
    let needed = async || {
        server.ok("GET", "/auth/metadata", "", Value::Null).await["needs_first_time_setup"].clone()
    };
    assert_eq!(needed().await, true);
    server.fails(400, "POST", PATH, "", body("short")).await;
    server
        .fails(400, "POST", PATH, "", body(&"x".repeat(73)))
        .await;
    server
        .fails(422, "POST", PATH, "", json!({"name": "Ada"}))
        .await;

    // Two at once: only one of them is first
    let (one, two) = tokio::join!(
        server.call("POST", PATH, "", body(PASSWORD)),
        server.call("POST", PATH, "", body(PASSWORD))
    );
    let mut codes = [one.0.as_u16(), two.0.as_u16()];
    codes.sort();
    assert_eq!(codes, [200, 409]);
    assert_eq!(needed().await, false);
    server.fails(409, "POST", PATH, "", body(PASSWORD)).await;
}

#[tokio::test]
async fn logging_in_and_out() {
    let (server, first) = Server::with_admin().await;
    let wrong = |email: &str, password: &str| json!({"email": email, "password": password});
    server
        .fails(
            401,
            "POST",
            "/auth/session",
            "",
            wrong("ada@example.com", "wrong"),
        )
        .await;
    server
        .fails(
            401,
            "POST",
            "/auth/session",
            "",
            wrong("nobody@example.com", PASSWORD),
        )
        .await;
    server
        .fails(
            401,
            "POST",
            "/auth/session",
            "",
            wrong("nobody@example.com", ""),
        )
        .await;

    let second = server.login(" ADA@example.com", PASSWORD).await;
    assert_eq!(second.len(), 40);
    let me = server.ok("GET", "/me", &second, Value::Null).await;
    assert_eq!((&me["kind"], &me["name"]), (&json!("user"), &json!("Ada")));

    server
        .ok("DELETE", "/auth/session", &second, Value::Null)
        .await;
    server.fails(401, "GET", "/me", &second, Value::Null).await;
    server.ok("GET", "/me", &first, Value::Null).await;
}

#[tokio::test]
async fn a_session_expires_some_time_after_its_last_use() {
    let (server, token) = Server::with_admin().await;
    const MINUTES_LEFT: &str =
        "SELECT round((julianday(expires_at) - julianday('now')) * 24 * 60) FROM session";
    let left = async || {
        let txn = server.app.weird_read_app().await.unwrap();
        let left = txn.call(|conn| conn.query_row(MINUTES_LEFT, [], |row| row.get::<_, f64>(0)));
        left.await.unwrap() as i64
    };
    assert_eq!(left().await, 24 * 60);

    // Using it puts that off again
    server
        .run("UPDATE session SET expires_at = datetime('now', '+5 minutes')")
        .await;
    server.allowed(&token).await;
    assert_eq!(left().await, 24 * 60);

    // A setting changes how long, both ways
    server
        .run("INSERT INTO config VALUES ('session.expiry_ms', jsonb('3600000'))")
        .await;
    server.allowed(&token).await;
    assert_eq!(left().await, 60);
    server
        .run("UPDATE config SET value = jsonb('\"soon\"')")
        .await;
    // One that isn't valid does nothing
    server.allowed(&token).await;
    assert_eq!(left().await, 24 * 60);
    server.run("DELETE FROM config").await;

    server
        .run("UPDATE session SET expires_at = datetime('now', '-1 second')")
        .await;
    server.fails(401, "GET", "/me", &token, Value::Null).await;
    server.login("ada@example.com", PASSWORD).await;
    assert_eq!(server.sql("SELECT count(*) FROM session").await, 1);
}

#[tokio::test]
async fn a_new_password_can_end_sessions() {
    let (server, here) = Server::with_admin().await;
    let body = |current: &str, new: &str, end_sessions: bool| json!({"current_password": current, "new_password": new, "end_sessions": end_sessions});
    const PATH: &str = "/me/password";
    server
        .fails(
            403,
            "POST",
            PATH,
            &here,
            body("wrong", "battery staple", true),
        )
        .await;
    server
        .ok("POST", PATH, &here, body(PASSWORD, "battery staple", false))
        .await;
    let old = json!({"email": "ada@example.com", "password": PASSWORD});
    server.fails(401, "POST", "/auth/session", "", old).await;
    let elsewhere = server.login("ada@example.com", "battery staple").await;
    server.ok("GET", "/me", &here, Value::Null).await;
    server
        .ok("POST", PATH, &here, body("battery staple", PASSWORD, true))
        .await;
    for token in [&here, &elsewhere] {
        server.fails(401, "GET", "/me", token, Value::Null).await;
    }

    // The same when an admin does it
    let admin = server.login("ada@example.com", PASSWORD).await;
    let (id, token) = server.add_user(&admin, "bob", READ).await;
    let path = format!("/admin/user/{id}/password");
    let set =
        |end_sessions: bool| json!({"password": "something new", "end_sessions": end_sessions});
    server.ok("POST", &path, &admin, set(false)).await;
    server.ok("GET", "/me", &token, Value::Null).await;
    server.ok("POST", &path, &admin, set(true)).await;
    server.fails(401, "GET", "/me", &token, Value::Null).await;

    let token = server.login("bob@example.com", "something new").await;
    server.ok("DELETE", &path, &admin, Value::Null).await;
    server.ok("GET", "/me", &token, Value::Null).await;
    let path = format!("{path}?end_sessions=true");
    server.ok("DELETE", &path, &admin, Value::Null).await;
    server.fails(401, "GET", "/me", &token, Value::Null).await;
    let login = json!({"email": "bob@example.com", "password": "something new"});
    server.fails(401, "POST", "/auth/session", "", login).await;
}

#[tokio::test]
async fn only_admins_get_into_admin() {
    let (server, admin) = Server::with_admin().await;
    let not_admin = [false, true, true, true];
    let (_, bob) = server.add_user(&admin, "bob", not_admin).await;
    let (_, key) = server.add_key(&admin, None, not_admin).await;
    let spec = serde_json::to_value(http_server::openapi()).unwrap();
    let mut count = 0;
    for (path, methods) in spec["paths"].as_object().unwrap() {
        let Some(path) = path.strip_prefix("/api/v1/admin/") else {
            continue;
        };
        for method in methods.as_object().unwrap().keys() {
            let (method, path) = (method.to_uppercase(), format!("/admin/{path}"));
            // Before it looks at anything else, such as whether the body makes sense
            server.fails(403, &method, &path, &bob, Value::Null).await;
            server.fails(403, &method, &path, &key, Value::Null).await;
            count += 1;
        }
    }
    assert!(count > 20);
}

#[tokio::test]
async fn an_invited_user_chooses_a_password() {
    let (server, admin) = Server::with_admin().await;
    let body = json!({"name": "bob", "email": "bob@example.com", "permission": permission(READ)});
    let bob = server.ok("POST", "/admin/user", &admin, body).await;
    assert_eq!(
        (&bob["state"], &bob["has_password"]),
        (&json!("invited"), &json!(false))
    );
    let bob = format!("/admin/user/{}", bob["id"].as_str().unwrap());
    let login = |password: &str| json!({"email": "bob@example.com", "password": password});
    server
        .fails(401, "POST", "/auth/session", "", login(""))
        .await;

    let link = async || {
        let path = format!("{bob}/password_reset");
        server.ok("POST", &path, &admin, Value::Null).await
    };
    let get = |code: &Value| format!("/auth/password_reset?code={}", code.as_str().unwrap());
    let complete = |code: &Value, password: &str| json!({"code": code, "name": "Bob", "password": password, "end_sessions": true});
    const PATH: &str = "/auth/password_reset";

    // Only the latest one works
    let old = link().await["code"].clone();
    let new = link().await;
    assert_eq!(new["kind"], "invite");
    let code = new["code"].clone();
    assert_eq!(code.as_str().unwrap().len(), 40);
    server.fails(404, "GET", &get(&old), "", Value::Null).await;
    server
        .fails(404, "POST", PATH, "", complete(&old, PASSWORD))
        .await;
    let info = server.ok("GET", &get(&code), "", Value::Null).await;
    assert_eq!(
        info,
        json!({"kind": "invite", "name": "bob", "email": "bob@example.com"})
    );

    // A bad password doesn't use it up, and two at once can't both use it
    server
        .fails(400, "POST", PATH, "", complete(&code, "short"))
        .await;
    let (one, two) = tokio::join!(
        server.call("POST", PATH, "", complete(&code, PASSWORD)),
        server.call("POST", PATH, "", complete(&code, PASSWORD))
    );
    let mut codes = [one.0.as_u16(), two.0.as_u16()];
    codes.sort();
    assert_eq!(codes, [204, 404]);
    let user = server.ok("GET", &bob, &admin, Value::Null).await;
    assert_eq!(
        (&user["state"], &user["name"]),
        (&json!("active"), &json!("Bob"))
    );
    let token = server.login("bob@example.com", PASSWORD).await;

    // From now on it's a reset
    let reset = link().await;
    assert_eq!(reset["kind"], "reset");
    let mut body = complete(&reset["code"], "battery staple");
    body["name"] = Value::Null;
    server.ok("POST", PATH, "", body).await;
    server.fails(401, "GET", "/me", &token, Value::Null).await;
    server
        .fails(401, "POST", "/auth/session", "", login(PASSWORD))
        .await;
    let token = server.login("bob@example.com", "battery staple").await;

    // Any other change to the password cancels it
    let me = |new: &str, old: &str| json!({"current_password": old, "new_password": new, "end_sessions": false});
    let set = json!({"password": PASSWORD, "end_sessions": false});
    let password = format!("{bob}/password");
    let code = link().await["code"].clone();
    server
        .ok(
            "POST",
            "/me/password",
            &token,
            me("something new", "battery staple"),
        )
        .await;
    server.fails(404, "GET", &get(&code), "", Value::Null).await;
    let code = link().await["code"].clone();
    server.ok("POST", &password, &admin, set).await;
    server.fails(404, "GET", &get(&code), "", Value::Null).await;
    let code = link().await["code"].clone();
    server.ok("DELETE", &password, &admin, Value::Null).await;
    server.fails(404, "GET", &get(&code), "", Value::Null).await;

    // Or it expires, after 48 hours
    let code = link().await["code"].clone();
    let hours = "SELECT CAST(round((julianday(expires_at) - julianday('now')) * 24) AS INTEGER) FROM password_reset";
    assert_eq!(server.sql(hours).await, 48);
    server
        .run("UPDATE password_reset SET expires_at = datetime('now', '-1 second')")
        .await;
    server.fails(404, "GET", &get(&code), "", Value::Null).await;
    server
        .fails(404, "POST", PATH, "", complete(&code, PASSWORD))
        .await;
}

#[tokio::test]
async fn the_home_screen_logs_in_with_a_pin() {
    let (server, admin) = Server::with_admin().await;
    let (bob, token) = server.add_user(&admin, "bob", READ).await;
    let ada = server.ok("GET", "/me", &admin, Value::Null).await["id"].clone();
    let invited =
        json!({"name": "Eve", "email": "eve@example.com", "permission": permission(READ)});
    server.ok("POST", "/admin/user", &admin, invited).await;
    const PATH: &str = "/auth/profile_session";
    let metadata = async || server.ok("GET", "/auth/metadata", "", Value::Null).await;
    let pin = |pin: &str| json!({"user_id": bob, "proof": {"kind": "pin", "pin": pin}});
    let none = |id: &str| json!({"user_id": id, "proof": {"kind": "none"}});
    let password =
        |said: &str| json!({"user_id": bob, "proof": {"kind": "password", "password": said}});
    let choose = |pin: Option<&str>| json!({"current_password": PASSWORD, "pin": pin});

    // It's off, and says nothing of who there is
    let off =
        json!({"needs_first_time_setup": false, "login_screen": "credentials", "profiles": []});
    assert_eq!(metadata().await, off);
    server
        .ok("POST", "/me/pin", &token, choose(Some("0123")))
        .await;
    for body in [pin("0123"), password(PASSWORD), none(&bob)] {
        server.fails(403, "POST", PATH, "", body).await;
    }

    const SETTING: &str = "/admin/config/auth.login_screen";
    server
        .fails(400, "PUT", SETTING, &admin, json!({"value": "family"}))
        .await;
    server
        .ok("PUT", SETTING, &admin, json!({"value": "home"}))
        .await;
    let profiles = async || metadata().await["profiles"].clone();
    let expected = |length: Value| {
        json!([
            {"user_id": ada, "name": "Ada", "pin_length": null},
            {"user_id": bob, "name": "bob", "pin_length": length},
        ])
    };
    assert_eq!(profiles().await, expected(json!(4)));
    let session = server.ok("POST", PATH, "", pin("0123")).await;
    server
        .ok(
            "GET",
            "/me",
            session["token"].as_str().unwrap(),
            Value::Null,
        )
        .await;
    server.fails(401, "POST", PATH, "", pin("123")).await;
    server.fails(401, "POST", PATH, "", none(&bob)).await;

    // Only with the password, and only a good one
    for bad in ["", "123", "1234567890123", "12a4", "١٢٣٤"] {
        server
            .fails(400, "POST", "/me/pin", &token, choose(Some(bad)))
            .await;
    }
    let wrong = json!({"current_password": "wrong", "pin": null});
    server.fails(403, "POST", "/me/pin", &token, wrong).await;

    // No PIN at all, but not for an admin
    server.ok("POST", "/me/pin", &token, choose(None)).await;
    assert_eq!(profiles().await, expected(json!(0)));
    server.ok("POST", PATH, "", none(&bob)).await;
    server.fails(401, "POST", PATH, "", pin("")).await;
    server
        .fails(400, "POST", "/me/pin", &admin, choose(None))
        .await;
    server
        .fails(401, "POST", PATH, "", none(ada.as_str().unwrap()))
        .await;
    let user = format!("/admin/user/{bob}");
    let promote = |allowed| json!({"permission": permission(allowed)});
    server.ok("PATCH", &user, &admin, promote(ALL)).await;
    assert_eq!(profiles().await, expected(Value::Null));
    server.fails(401, "POST", PATH, "", none(&bob)).await;
    server.ok("POST", PATH, "", password(PASSWORD)).await;
    // One who has a PIN keeps it
    server
        .ok("POST", "/me/pin", &token, choose(Some("123456789012")))
        .await;
    server.ok("PATCH", &user, &admin, promote(ALL)).await;
    assert_eq!(profiles().await, expected(json!(12)));

    // Any change to the password deletes it
    let mine =
        json!({"current_password": PASSWORD, "new_password": PASSWORD, "end_sessions": false});
    server.ok("POST", "/me/password", &token, mine).await;
    assert_eq!(profiles().await, expected(Value::Null));
    server
        .ok("POST", "/me/pin", &token, choose(Some("1234")))
        .await;
    let set = json!({"password": PASSWORD, "end_sessions": false});
    server
        .ok("POST", &format!("{user}/password"), &admin, set)
        .await;
    assert_eq!(profiles().await, expected(Value::Null));
    server
        .ok("POST", "/me/pin", &token, choose(Some("1234")))
        .await;
    let link = format!("{user}/password_reset");
    let code = server.ok("POST", &link, &admin, Value::Null).await["code"].clone();
    let body = json!({"code": code, "password": PASSWORD, "end_sessions": false});
    server.ok("POST", "/auth/password_reset", "", body).await;
    assert_eq!(profiles().await, expected(Value::Null));

    // Whoever can't log in isn't there
    server
        .ok("POST", "/me/pin", &token, choose(Some("1234")))
        .await;
    server
        .ok("PATCH", &user, &admin, json!({"disabled": true}))
        .await;
    assert_eq!(profiles().await.as_array().unwrap().len(), 1);
    server.fails(401, "POST", PATH, "", pin("1234")).await;
    server
        .ok("PATCH", &user, &admin, json!({"disabled": false}))
        .await;
    server.ok("POST", PATH, "", pin("1234")).await;
    server
        .ok("DELETE", &format!("{user}/password"), &admin, Value::Null)
        .await;
    assert_eq!(profiles().await.as_array().unwrap().len(), 1);
    assert_eq!(server.sql("SELECT count(*) FROM user_pin").await, 0);
}

#[tokio::test]
async fn admins_set_pins() {
    let (server, admin) = Server::with_admin().await;
    let (bob, _) = server.add_user(&admin, "bob", READ).await;
    let user = format!("/admin/user/{bob}");
    let path = format!("{user}/pin");
    let pin = |pin: Option<&str>| json!({"pin": pin});
    let length = async || {
        let found = server
            .ok("GET", "/admin/user/search?q=bob", &admin, Value::Null)
            .await;
        let user = server.ok("GET", &user, &admin, Value::Null).await;
        assert_eq!(found["records"][0], user);
        user["pin_length"].clone()
    };
    assert_eq!(length().await, Value::Null);
    server
        .fails(400, "POST", &path, &admin, pin(Some("12")))
        .await;
    server.ok("POST", &path, &admin, pin(Some("12345"))).await;
    assert_eq!(length().await, 5);
    server.ok("POST", &path, &admin, pin(None)).await;
    assert_eq!(length().await, 0);
    server.ok("DELETE", &path, &admin, Value::Null).await;
    assert_eq!(length().await, Value::Null);

    // Not to nobody, nor without a password, nor none for an admin
    let nobody = "/admin/user/usr_00000000000000000000000000/pin";
    server
        .fails(404, "POST", nobody, &admin, pin(Some("1234")))
        .await;
    server
        .fails(404, "DELETE", nobody, &admin, Value::Null)
        .await;
    let promote = json!({"permission": permission(ALL)});
    server.ok("PATCH", &user, &admin, promote).await;
    server.fails(400, "POST", &path, &admin, pin(None)).await;
    server
        .ok("DELETE", &format!("{user}/password"), &admin, Value::Null)
        .await;
    server
        .fails(400, "POST", &path, &admin, pin(Some("1234")))
        .await;
}

#[tokio::test]
async fn guessing_is_slow() {
    let (server, admin) = Server::with_admin().await;
    let (bob, token) = server.add_user(&admin, "bob", READ).await;
    let body = json!({"current_password": PASSWORD, "pin": "1234"});
    server.ok("POST", "/me/pin", &token, body).await;
    let home = json!({"value": "home"});
    server
        .ok("PUT", "/admin/config/auth.login_screen", &admin, home)
        .await;
    let email = |email: &str, password: &str| json!({"email": email, "password": password});
    let pin = |pin: &str| json!({"user_id": bob, "proof": {"kind": "pin", "pin": pin}});

    // Passwords and PINs count together, wherever they're asked for
    for _ in 0..4 {
        server
            .fails(401, "POST", "/auth/profile_session", "", pin("0000"))
            .await;
        server
            .fails(
                401,
                "POST",
                "/auth/session",
                "",
                email("Bob@example.com", "wrong"),
            )
            .await;
    }
    let body = json!({"current_password": "wrong", "pin": "1234"});
    for _ in 0..2 {
        server
            .fails(403, "POST", "/me/pin", &token, body.clone())
            .await;
    }
    server
        .fails(429, "POST", "/auth/profile_session", "", pin("1234"))
        .await;
    server
        .fails(
            429,
            "POST",
            "/auth/session",
            "",
            email("bob@example.com", PASSWORD),
        )
        .await;
    server.fails(429, "POST", "/me/pin", &token, body).await;
    // Whoever is logged in stays so, and it's nobody else's problem
    server.ok("GET", "/me", &token, Value::Null).await;
    server.login("ada@example.com", PASSWORD).await;

    // It's the same for somebody who doesn't exist
    for _ in 0..10 {
        server
            .fails(
                401,
                "POST",
                "/auth/session",
                "",
                email("eve@example.com", "x"),
            )
            .await;
    }
    server
        .fails(
            429,
            "POST",
            "/auth/session",
            "",
            email("EVE@example.com", "x"),
        )
        .await;
}

#[tokio::test]
async fn a_disabled_user_cant_do_anything() {
    let (server, admin) = Server::with_admin().await;
    let (id, token) = server.add_user(&admin, "bob", READ).await;
    let (_, key) = server.add_key(&admin, Some(&id), READ).await;
    let bob = format!("/admin/user/{id}");
    let link = format!("{bob}/password_reset");
    let code = server.ok("POST", &link, &admin, Value::Null).await["code"].clone();

    let user = server
        .ok("PATCH", &bob, &admin, json!({"disabled": true}))
        .await;
    assert_eq!(user["state"], "disabled");
    assert_eq!(server.sql("SELECT count(*) FROM session").await, 1);
    let login = json!({"email": "bob@example.com", "password": PASSWORD});
    server.fails(401, "GET", "/me", &token, Value::Null).await;
    server.fails(401, "GET", "/me", &key, Value::Null).await;
    server.fails(401, "POST", "/auth/session", "", login).await;
    let path = format!("/auth/password_reset?code={}", code.as_str().unwrap());
    server.fails(404, "GET", &path, "", Value::Null).await;
    server.fails(409, "POST", &link, &admin, Value::Null).await;
    // Even if a session were left
    server.run("INSERT INTO session SELECT 'ses_00000000000000000000000000', 'am_ss_x', id, datetime('now'), datetime('now'), datetime('now', '+1 day'), NULL, NULL FROM user WHERE state = 'disabled'").await;
    server
        .fails(401, "GET", "/me", "am_ss_x", Value::Null)
        .await;
    server
        .run("DELETE FROM session WHERE id = 'ses_00000000000000000000000000'")
        .await;

    let user = server
        .ok("PATCH", &bob, &admin, json!({"disabled": false}))
        .await;
    assert_eq!(user["state"], "active");
    server.ok("GET", "/me", &key, Value::Null).await;
    server.login("bob@example.com", PASSWORD).await;

    // Without a password, they need one first
    server
        .ok("DELETE", &format!("{bob}/password"), &admin, Value::Null)
        .await;
    for (disabled, state) in [(false, "active"), (true, "disabled"), (false, "invited")] {
        let user = server
            .ok("PATCH", &bob, &admin, json!({"disabled": disabled}))
            .await;
        assert_eq!(user["state"], state);
    }
}

#[tokio::test]
async fn sessions_can_be_seen_and_ended() {
    let (server, admin) = Server::with_admin().await;
    let (id, one) = server.add_user(&admin, "bob", NONE).await;
    let two = server.login("bob@example.com", PASSWORD).await;
    server.login("bob@example.com", PASSWORD).await;
    let (_, eve) = server.add_user(&admin, "eve", NONE).await;
    let theirs = format!("/admin/user/{id}/session");

    let request = Request::get("/api/v1/me/session")
        .header("authorization", format!("Bearer {two}"))
        .header("user-agent", "Test/1.0")
        .header("x-forwarded-for", "10.9.9.9, 192.168.1.20")
        .body(Body::empty())
        .unwrap();
    assert!(
        server
            .router
            .clone()
            .oneshot(request)
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let sessions = server.ok("GET", &theirs, &admin, Value::Null).await;
    let sessions = sessions.as_array().unwrap();
    assert_eq!(sessions.len(), 3);
    assert_eq!(
        (&sessions[0]["ip"], &sessions[0]["user_agent"]),
        (&json!("10.9.9.9"), &json!("Test/1.0"))
    );
    assert!(sessions.iter().all(|s| s["is_this"] == false));
    assert!(!json!(sessions).to_string().contains("am_ss_"));

    let mine = async |token: &str| server.ok("GET", "/me/session", token, Value::Null).await;
    let sessions = mine(&one).await;
    let this = |s: &&Value| s["is_this"] == true;
    let sessions = sessions.as_array().unwrap();
    assert_eq!(sessions.iter().filter(this).count(), 1);
    let one_id = sessions.iter().find(this).unwrap()["id"].as_str().unwrap();

    // Not someone else's
    let path = format!("/me/session/{one_id}");
    server.fails(404, "DELETE", &path, &eve, Value::Null).await;
    server.ok("DELETE", &path, &two, Value::Null).await;
    server.fails(401, "GET", "/me", &one, Value::Null).await;
    let two_id = mine(&two).await[0]["id"].as_str().unwrap().to_string();
    server
        .ok("DELETE", &format!("{theirs}/{two_id}"), &admin, Value::Null)
        .await;
    server
        .fails(
            404,
            "DELETE",
            &format!("{theirs}/{two_id}"),
            &admin,
            Value::Null,
        )
        .await;
    server.ok("DELETE", &theirs, &admin, Value::Null).await;
    assert_eq!(
        server.ok("GET", &theirs, &admin, Value::Null).await,
        json!([])
    );

    server.ok("DELETE", "/me/session", &eve, Value::Null).await;
    server.fails(401, "GET", "/me", &eve, Value::Null).await;
    server.ok("GET", "/me", &admin, Value::Null).await;
}

#[tokio::test]
async fn people_change_their_own_name_and_email() {
    let (server, admin) = Server::with_admin().await;
    let (_, bob) = server.add_user(&admin, "bob", NONE).await;
    let set = async |body: Value| server.ok("PATCH", "/me", &bob, body).await;
    // The same email isn't a change
    let me = set(json!({"name": " Bob ", "email": "bob@example.com"})).await;
    assert_eq!(
        (&me["name"], &me["email"]),
        (&json!("Bob"), &json!("bob@example.com"))
    );

    let fails = async |code, body: Value| server.fails(code, "PATCH", "/me", &bob, body).await;
    fails(403, json!({"email": "robert@example.com"})).await;
    fails(
        403,
        json!({"email": "robert@example.com", "current_password": "wrong"}),
    )
    .await;
    fails(
        409,
        json!({"email": "ada@example.com", "current_password": PASSWORD}),
    )
    .await;
    fails(422, json!({"permission": permission(ALL)})).await;
    let body = json!({"email": "robert@example.com", "current_password": PASSWORD});
    assert_eq!(set(body).await["email"], "robert@example.com");
    server.login("robert@example.com", PASSWORD).await;

    let (_, key) = server.add_key(&admin, None, ALL).await;
    server
        .fails(403, "PATCH", "/me", &key, json!({"name": "x"}))
        .await;
    server
        .fails(403, "GET", "/me/session", &key, Value::Null)
        .await;
}

#[tokio::test]
async fn settings_are_checked() {
    let (server, admin) = Server::with_admin().await;
    let find = async |id: &str| {
        let all = server.ok("GET", "/admin/config", &admin, Value::Null).await;
        let mut all = all.as_array().unwrap().iter();
        all.find(|entry| entry["id"] == id).cloned()
    };
    const ID: &str = "session.expiry_ms";
    const PATH: &str = "/admin/config/session.expiry_ms";
    let default = find(ID).await.unwrap();
    assert_eq!(
        (&default["value"], &default["is_set"]),
        (&json!(86_400_000), &json!(false))
    );

    server
        .fails(400, "PUT", PATH, &admin, json!({"value": 1}))
        .await;
    server
        .fails(400, "PUT", PATH, &admin, json!({"value": "soon"}))
        .await;
    server
        .fails(
            404,
            "PUT",
            "/admin/config/nope",
            &admin,
            json!({"value": 1}),
        )
        .await;
    let set = server
        .ok("PUT", PATH, &admin, json!({"value": 3_600_000}))
        .await;
    assert_eq!(
        (&set["value"], &set["is_set"]),
        (&json!(3_600_000), &json!(true))
    );
    assert_eq!(find(ID).await.unwrap(), set);
    server.ok("DELETE", PATH, &admin, Value::Null).await;
    assert_eq!(find(ID).await.unwrap(), default);

    // Whatever else got into the table shows, and can go
    server
        .run("INSERT INTO config VALUES ('old.one', jsonb('5')), ('session.expiry_ms', jsonb('1'))")
        .await;
    let bad = find(ID).await.unwrap();
    assert_eq!(bad["value"], 1);
    assert!(bad["problem"].as_str().unwrap().contains("5 minutes"));
    assert_eq!(find("old.one").await.unwrap()["name"], Value::Null);
    server
        .ok("DELETE", "/admin/config/old.one", &admin, Value::Null)
        .await;
    assert_eq!(find("old.one").await, None);
}

#[tokio::test]
async fn admins_manage_users() {
    let (server, admin) = Server::with_admin().await;
    let (bob, bob_token) = server.add_user(&admin, "bob", READ).await;
    let path = format!("/admin/user/{bob}");
    assert_eq!(server.allowed(&bob_token).await, permission(READ));

    for (method, path, body) in [
        ("GET", "/admin/user/search", Value::Null),
        ("GET", path.as_str(), Value::Null),
        (
            "PATCH",
            path.as_str(),
            json!({"permission": permission(ALL)}),
        ),
        ("DELETE", path.as_str(), Value::Null),
    ] {
        server.fails(403, method, path, &bob_token, body).await;
    }

    // A change counts at once, and leaves the rest alone
    let body = json!({"permission": permission([false, true, false, true])});
    let user = server.ok("PATCH", &path, &admin, body).await;
    assert_eq!(
        (&user["name"], &user["email"]),
        (&json!("bob"), &json!("bob@example.com"))
    );
    assert_eq!(server.allowed(&bob_token).await["play"], true);

    server
        .fails(
            409,
            "PATCH",
            &path,
            &admin,
            json!({"email": "ADA@example.com"}),
        )
        .await;
    server
        .fails(400, "PATCH", &path, &admin, json!({"email": "bob"}))
        .await;
    server
        .fails(400, "PATCH", &path, &admin, json!({"name": " "}))
        .await;
    server
        .fails(422, "PATCH", &path, &admin, json!({"nmae": "Bob"}))
        .await;
    server
        .fails(404, "GET", "/admin/user/nonsense", &admin, Value::Null)
        .await;

    server.ok("DELETE", &path, &admin, Value::Null).await;
    server
        .fails(401, "GET", "/me", &bob_token, Value::Null)
        .await;
    server.fails(404, "GET", &path, &admin, Value::Null).await;
}

#[tokio::test]
async fn there_is_always_an_admin() {
    let (server, admin) = Server::with_admin().await;
    let me = server.ok("GET", "/me", &admin, Value::Null).await;
    let path = format!("/admin/user/{}", me["id"].as_str().unwrap());
    // An API key can't stand in for one
    server.add_key(&admin, None, ALL).await;
    server
        .fails(
            409,
            "PATCH",
            &path,
            &admin,
            json!({"permission": permission(READ)}),
        )
        .await;
    server
        .fails(409, "DELETE", &path, &admin, Value::Null)
        .await;
    server
        .fails(409, "PATCH", &path, &admin, json!({"disabled": true}))
        .await;
    let password = format!("{path}/password");
    server
        .fails(409, "DELETE", &password, &admin, Value::Null)
        .await;
    assert_eq!(server.allowed(&admin).await, permission(ALL));

    // Nor can one who can't log in
    let invited = json!({"name": "eve", "email": "eve@example.com", "permission": permission(ALL)});
    server.ok("POST", "/admin/user", &admin, invited).await;
    server
        .fails(409, "DELETE", &path, &admin, Value::Null)
        .await;

    server.add_user(&admin, "bob", ALL).await;
    server.ok("DELETE", &path, &admin, Value::Null).await;
}

#[tokio::test]
async fn an_api_key_does_no_more_than_its_owner() {
    let (server, admin) = Server::with_admin().await;
    // Admin implies the rest, for a key too
    let (_, service) = server
        .add_key(&admin, None, [true, false, false, false])
        .await;
    assert_eq!(server.allowed(&service).await, permission(ALL));

    let (bob, _) = server.add_user(&admin, "bob", READ).await;
    let (key_id, key) = server.add_key(&admin, Some(&bob), ALL).await;
    assert_eq!(key.len(), 40);
    assert_eq!(server.allowed(&key).await, permission(READ));
    server
        .fails(403, "GET", "/admin/user/search", &key, Value::Null)
        .await;

    let set = async |allowed| {
        let body = json!({"permission": permission(allowed)});
        server
            .ok("PATCH", &format!("/admin/user/{bob}"), &admin, body)
            .await;
    };
    set(NONE).await;
    assert_eq!(server.allowed(&key).await, permission(NONE));
    set([true, false, false, false]).await;
    assert_eq!(server.allowed(&key).await, permission(ALL));
    let body = json!({"permission": permission(READ)});
    server
        .ok("PATCH", &format!("/admin/api_key/{key_id}"), &admin, body)
        .await;
    assert_eq!(server.allowed(&key).await, permission(READ));

    // Its keys and permissions go with a user
    server
        .ok("DELETE", &format!("/admin/user/{bob}"), &admin, Value::Null)
        .await;
    server.fails(401, "GET", "/me", &key, Value::Null).await;
    assert_eq!(server.sql("SELECT count(*) FROM permission").await, 2);
}

#[tokio::test]
async fn admins_manage_api_keys() {
    let (server, admin) = Server::with_admin().await;
    let (bob, _) = server.add_user(&admin, "bob", READ).await;
    let (key_id, key) = server.add_key(&admin, Some(&bob), READ).await;
    server.add_key(&admin, None, READ).await;
    let path = format!("/admin/api_key/{key_id}");
    let nobody = json!({"name": "key", "owner": "usr_00000000000000000000000000", "permission": permission(READ)});
    server
        .fails(400, "POST", "/admin/api_key", &admin, nobody)
        .await;

    let all = server
        .ok("GET", "/admin/api_key/search", &admin, Value::Null)
        .await;
    assert_eq!(all["records"][0]["owner"], Value::Null);
    assert_eq!(
        all["records"][1]["owner"],
        json!({"id": bob, "name": "bob"})
    );

    // Even its owner's password isn't a key's to change
    let body =
        json!({"current_password": PASSWORD, "new_password": PASSWORD, "end_sessions": false});
    server.fails(403, "POST", "/me/password", &key, body).await;

    // The key itself is shown only when it's made
    let shown = server.ok("GET", &path, &admin, Value::Null).await;
    assert_eq!(shown["hint"], key[..10]);
    assert!(!shown.to_string().contains(&key));
    let renamed = server
        .ok("PATCH", &path, &admin, json!({"name": "Sonos"}))
        .await;
    assert_eq!(renamed["name"], "Sonos");

    server.ok("DELETE", &path, &admin, Value::Null).await;
    server.fails(401, "GET", "/me", &key, Value::Null).await;
    server.fails(404, "GET", &path, &admin, Value::Null).await;
}

#[tokio::test]
async fn lists_have_pages() {
    let (server, admin) = Server::with_admin().await;
    for name in ["bob", "Bobby", "eve"] {
        server.add_user(&admin, name, READ).await;
    }
    let mut names = Vec::new();
    let mut cursor = String::new();
    loop {
        let path = format!("/admin/user/search?limit=2{cursor}");
        let page = server.ok("GET", &path, &admin, Value::Null).await;
        for user in page["records"].as_array().unwrap() {
            names.push(user["name"].as_str().unwrap().to_string());
        }
        let Some(next) = page["next_cursor"].as_str() else {
            break;
        };
        cursor = format!("&cursor={next}");
    }
    assert_eq!(names, ["eve", "Bobby", "bob", "Ada"]);

    let page = server
        .ok("GET", "/admin/user/search?q=BOB", &admin, Value::Null)
        .await;
    assert_eq!(page["records"].as_array().unwrap().len(), 2);
    for bad in ["limit=0", "limit=201", "limit=x", "cursor=nonsense"] {
        let path = format!("/admin/user/search?{bad}");
        server.fails(400, "GET", &path, &admin, Value::Null).await;
    }
}

#[tokio::test]
async fn admins_manage_libraries() {
    let (server, admin) = Server::with_admin().await;
    let ok = async |method, path: &str, body| server.ok(method, path, &admin, body).await;
    let mut ids = Vec::new();
    for name in ["One", "Two", "Three"] {
        let library = ok("POST", "/admin/library", json!({"name": name})).await;
        assert_eq!(library["library"]["name"], name);
        assert_eq!(library["problem"], Value::Null);
        ids.push(library["id"].as_str().unwrap().to_string());
    }
    let one = format!("/library/{}", ids[0]);
    let manage = format!("/admin{one}");
    let renamed = ok("PATCH", &manage, json!({"name": "First"})).await;
    assert_eq!(renamed["library"]["name"], "First");
    assert_eq!(ok("GET", &one, Value::Null).await, renamed);

    let first = ok("GET", "/library/search?limit=2", Value::Null).await;
    assert_eq!(first["records"][0]["id"], ids[2]);
    assert_eq!(first["records"].as_array().unwrap().len(), 2);
    let next = first["next_cursor"].as_str().unwrap();
    let next = format!("/library/search?limit=2&cursor={next}");
    let last = ok("GET", &next, Value::Null).await;
    assert_eq!(last["records"], json!([renamed]));
    assert_eq!(last["next_cursor"], Value::Null);
    let found = ok("GET", "/library/search?q=THR", Value::Null).await;
    assert_eq!(found["records"][0]["id"], ids[2]);
    assert_eq!(found["records"].as_array().unwrap().len(), 1);

    let fork = ok("POST", &format!("{manage}/fork"), json!({"name": "Fork"})).await;
    assert_eq!(fork["library"]["forked_from"], ids[0]);
    let source = json!({"source": fork["id"]});
    let replaced = ok("POST", &format!("{manage}/replace_with"), source).await;
    assert_eq!(replaced, renamed);
    ok("POST", "/admin/library/refresh", Value::Null).await;
    ok("DELETE", &manage, Value::Null).await;

    let fails = async |code, method, path: &str, body| {
        server.fails(code, method, path, &admin, body).await;
    };
    fails(404, "GET", &one, Value::Null).await;
    fails(404, "DELETE", &manage, Value::Null).await;
    fails(404, "GET", "/library/..%2Famusic", Value::Null).await;
    fails(400, "POST", "/admin/library", json!({"name": " "})).await;
    fails(400, "GET", "/library/search?cursor=x", Value::Null).await;
    fails(400, "GET", "/library/search?limit=0", Value::Null).await;
}

#[tokio::test]
async fn players_get_music_without_a_login() {
    let (server, admin) = Server::with_admin().await;
    let info = server.ok("GET", "/admin/server", &admin, Value::Null).await;
    let root = server.app.args.media_root.clone();
    assert_eq!(info["media_root"], json!(root));
    let music = root.join("Classical");
    let nfd = music.join("Dvor\u{30c}a\u{301}k");
    std::fs::create_dir_all(&nfd).unwrap();
    std::fs::write(nfd.join("a.M4A"), "0123456789").unwrap();
    std::fs::write(music.join("notes.txt"), "secret").unwrap();

    let library = json!({"name": "One"});
    let library = server.ok("POST", "/admin/library", &admin, library).await;
    assert_eq!(library["media_root_subpath"], Value::Null);
    let id = library["id"].as_str().unwrap();
    let manage = format!("/admin/library/{id}");
    let track = |n: u8| format!("rec_0000000000000000000000000{n}");
    let paths = [
        "Dvo\u{159}\u{e1}k/a.M4A",
        "gone.m4a",
        "../a.m4a",
        "notes.txt",
    ];
    let mut sql = String::from("INSERT INTO rec (id, name) VALUES ('rec_x', 'R');");
    for (n, path) in (1..).zip(paths) {
        let id = track(n);
        sql += &format!(
            "INSERT INTO asset (id, path, mtime, title) VALUES ('ast_{n}', '{path}', 0, 'T');
             INSERT INTO rec (id, parent_id, position, asset_id)
             VALUES ('{id}', 'rec_x', {n}, 'ast_{n}');"
        );
    }
    let db = server.app.libraries.get(id.parse().unwrap()).unwrap();
    let txn = db.write().await.unwrap();
    txn.call(move |conn| conn.execute_batch(&sql))
        .await
        .unwrap();
    txn.commit().await.unwrap();

    let get = async |method: &str, library: &str, rest: String, range: Option<&str>| {
        let mut request = Request::builder()
            .method(method)
            .uri(url(&format!("/media/{library}/{rest}")));
        if let Some(range) = range {
            request = request.header("range", range);
        }
        let request = request.body(Body::empty()).unwrap();
        let response = server.router.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        (parts, String::from_utf8(body.to_vec()).unwrap())
    };
    let file = format!("{}/original.m4a", track(1));

    // An empty library has no folder yet, and an admin can only choose one that's there
    assert_eq!(get("GET", id, file.clone(), None).await.0.status, 404);
    for bad in [
        json!(music),
        json!("music"),
        json!(".."),
        json!("Classical/.."),
    ] {
        let body = json!({"media_root_subpath": bad});
        server.fails(400, "PATCH", &manage, &admin, body).await;
    }
    let body = json!({"media_root_subpath": "Classical/"});
    let changed = server.ok("PATCH", &manage, &admin, body).await;
    assert_eq!(changed["media_root_subpath"], "Classical");

    let (all, body) = get("GET", id, file.clone(), None).await;
    assert_eq!((all.status.as_u16(), body.as_str()), (200, "0123456789"));
    assert_eq!(all.headers["content-type"], "audio/mp4");
    assert_eq!(all.headers["accept-ranges"], "bytes");
    for name in ["original", "original.x"] {
        let (_, body) = get("GET", id, format!("{}/{name}", track(1)), None).await;
        assert_eq!(body, "0123456789");
    }
    let (part, body) = get("GET", id, file.clone(), Some("bytes=2-4")).await;
    assert_eq!((part.status.as_u16(), body.as_str()), (206, "234"));
    assert_eq!(part.headers["content-range"], "bytes 2-4/10");
    let (none, _) = get("GET", id, file.clone(), Some("bytes=50-")).await;
    assert_eq!(none.status, 416);
    let (head, body) = get("HEAD", id, file.clone(), None).await;
    assert_eq!((head.status.as_u16(), body.as_str()), (200, ""));
    assert_eq!(head.headers["content-length"], "10");

    // Nor is there anything outside its folder, even in the media root
    std::fs::write(root.join("a.m4a"), "x").unwrap();

    // Nothing says what's wrong
    let mut wrong = vec![
        format!("{}/originals", track(1)),
        format!("{}/transcode.mp3", track(1)),
        format!("{}/flac-48000.flac", track(1)),
        format!("{}/original.txt", track(4)),
        "nonsense/original.m4a".into(),
    ];
    wrong.extend([2, 3, 9].map(|n| format!("{}/original.m4a", track(n))));
    let expected = r#"{"error":"No such file"}"#;
    for rest in wrong {
        let (parts, body) = get("GET", id, rest.clone(), None).await;
        assert_eq!(
            (parts.status.as_u16(), body.as_str()),
            (404, expected),
            "{rest}"
        );
    }
    for library in ["lib_00000000000000000000000009", "nonsense"] {
        let (parts, body) = get("GET", library, file.clone(), None).await;
        assert_eq!((parts.status.as_u16(), body.as_str()), (404, expected));
    }

    // A fork has its music in the same place, and keeps it when the first one's changes
    let name = json!({"name": "Fork"});
    let fork = server
        .ok("POST", &format!("{manage}/fork"), &admin, name)
        .await;
    assert_eq!(fork["media_root_subpath"], changed["media_root_subpath"]);
    let (parts, _) = get("GET", fork["id"].as_str().unwrap(), file.clone(), None).await;
    assert_eq!(parts.status, 200);
    let reset = json!({"media_root_subpath": null});
    let reset = server.ok("PATCH", &manage, &admin, reset).await;
    assert_eq!(reset["media_root_subpath"], Value::Null);
    assert_eq!(get("GET", id, file, None).await.0.status, 404);
}

#[tokio::test]
async fn says_what_players_do_as_it_happens() {
    let (server, admin) = Server::with_admin().await;
    let house = House::new(&["Den"]).await;
    let off = json!({"value": false});
    let discovery = "/admin/config/media_player.sonos.discovery";
    server.ok("PUT", discovery, &admin, off).await;
    let host = json!({"value": house.host()});
    server
        .ok(
            "PUT",
            "/admin/config/media_player.sonos.bootstrap_host",
            &admin,
            host,
        )
        .await;
    let running = server.app.clone();
    let running = tokio::spawn(async move { running.run().await });

    let (_, reader) = server
        .add_user(&admin, "reader", [false, true, false, false])
        .await;
    server
        .fails(403, "GET", "/player/watch", &reader, Value::Null)
        .await;
    server
        .fails(403, "GET", "/admin/media_player", &reader, Value::Null)
        .await;
    let request = Request::builder()
        .uri(url("/player/watch"))
        .header("authorization", format!("Bearer {admin}"))
        .body(Body::empty())
        .unwrap();
    let response = server.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let mut body = response.into_body();
    let mut heard = String::new();
    let mut until = async |what: &str| {
        let more = async {
            while !heard.contains(what) {
                let frame = body.frame().await.expect("it ended").unwrap();
                heard += std::str::from_utf8(&frame.into_data().unwrap()).unwrap();
            }
        };
        timeout(Duration::from_secs(5), more).await.expect(what);
        std::mem::take(&mut heard)
    };
    until(
        r#""kind":"players","players":[{"id":"sonos_RINCON_0","protocol_id":"sonos","name":"Den""#,
    )
    .await;
    let volume = json!({"volume": 33});
    server
        .ok("PATCH", "/player/sonos_RINCON_0", &admin, volume)
        .await;
    let news = until(r#""volume":33"#).await;
    assert!(news.contains(r#""kind":"player","player":{"#), "{news}");

    let kinds = server
        .ok("GET", "/admin/media_player", &admin, Value::Null)
        .await;
    assert_eq!(
        (&kinds[0]["name"], &kinds[0]["state"]),
        (&json!("Sonos"), &json!("running"))
    );
    assert_eq!(kinds[0]["players"][0]["name"], "Den");
    server
        .ok("POST", "/admin/media_player/restart", &admin, Value::Null)
        .await;

    // Turned off, its players are gone. Turned on, they're back
    let (sonos, on) = ("/admin/media_player/sonos", json!({"enabled": true}));
    server.fails(403, "PATCH", sonos, &reader, on.clone()).await;
    let other = "/admin/media_player/other";
    server.fails(404, "PATCH", other, &admin, on.clone()).await;
    let off = json!({"enabled": false});
    server.ok("PATCH", sonos, &admin, off).await;
    until(r#""kind":"players","players":[]"#).await;
    let kinds = server
        .ok("GET", "/admin/media_player", &admin, Value::Null)
        .await;
    assert_eq!(
        (&kinds[0]["enabled"], &kinds[0]["state"]),
        (&json!(false), &json!("off"))
    );
    let volume = json!({"volume": 5});
    let den = "/player/sonos_RINCON_0";
    server.fails(404, "PATCH", den, &admin, volume).await;
    server.ok("PATCH", sonos, &admin, on).await;
    until(r#""players":[{"id":"sonos_RINCON_0""#).await;

    // Nobody has to hang up first
    server.app.shutdown.cancel();
    let end = async { while body.frame().await.is_some() {} };
    timeout(Duration::from_secs(5), end).await.unwrap();
    running.await.unwrap();
}

/// Everything a line says, by name, wherever it's from.
fn facts(line: &Value) -> Value {
    let mut facts = serde_json::Map::new();
    let spans = line["spans"].as_array().unwrap().iter();
    let all = spans.map(|span| &span["fields"]).chain([&line["fields"]]);
    for fields in all {
        facts.extend(fields.as_object().unwrap().clone());
    }
    facts.into()
}

#[tokio::test]
async fn admins_read_the_log() {
    let (server, admin) = Server::with_admin().await;
    let house = House::new(&["Den"]).await;
    let (key_id, key) = server.add_key(&admin, None, READ).await;
    let _listening = server.app.logs.test_listen();
    let get = async |page: &str| {
        let path = format!("/admin/log{page}");
        server.ok("GET", &path, &admin, Value::Null).await
    };
    for path in ["/admin/log", "/admin/log/watch"] {
        server.fails(403, "GET", path, &key, Value::Null).await;
    }
    let empty = get("").await;
    assert_eq!(
        (&empty["lines"], &empty["next_seq"]),
        (&json!([]), &json!(0))
    );

    let request = Request::builder()
        .uri(url("/admin/log/watch"))
        .header("authorization", format!("Bearer {admin}"))
        .body(Body::empty())
        .unwrap();
    let response = server.router.clone().oneshot(request).await.unwrap();
    let mut body = response.into_body();
    let mut notice = async || {
        let frame = timeout(Duration::from_secs(5), body.frame()).await;
        let data = frame.unwrap().unwrap().unwrap().into_data().unwrap();
        let text = std::str::from_utf8(&data).unwrap();
        let json = text.strip_prefix("data: ").unwrap();
        serde_json::from_str::<Value>(json.trim()).unwrap()
    };
    // The first one comes at once, and asking doesn't log anything
    assert_eq!(notice().await["next_seq"], 0);

    // A request says who, and in which library. What a library is called is nobody's business
    let library = "lib_01maq9xab7e26by9jd7377hzfk";
    let fork = format!("/admin/library/{library}/fork");
    server
        .fails(403, "POST", &fork, &key, json!({"name": "x"}))
        .await;
    let page = get("").await;
    // Who asks isn't known yet when it starts
    assert_eq!(page["lines"][0]["message"], "started");
    let line = &page["lines"][1];
    assert_eq!(
        (&line["component"], &line["message"]),
        (&json!("api_metadata"), &json!("finished"))
    );
    let said = facts(line);
    assert_eq!(said["api_key_id"], json!(key_id));
    assert_eq!(said["library_id"], library);
    assert_eq!(said["route"], "/api/v1/admin/library/{library_id}/fork");
    assert_eq!(said["url"], format!("/api/v1/admin/library/{library}/fork"));
    assert!(said["error"].as_str().unwrap().contains("admin"));
    assert_eq!(
        (&said["method"], &said["status_code"]),
        (&json!("POST"), &json!(403))
    );
    assert!(said["request_id"].is_string());
    let range = notice().await;
    assert_eq!(
        (&range["next_seq"], &range["boot_id"]),
        (&json!(2), &page["boot_id"])
    );

    // What a speaker does says which one it is, whoever wanted it
    server.app.test_follow(&house).await;
    let volume = json!({"volume": 33});
    let den = "/player/sonos_RINCON_0";
    server.ok("PATCH", den, &admin, volume).await;
    let lines = get("?lo=2").await["lines"].clone();
    let lines = lines.as_array().unwrap();
    let find = |message: &str| {
        lines
            .iter()
            .find(|line| line["message"] == message)
            .unwrap()
    };
    for message in ["found a speaker", "telling the speaker"] {
        let line = find(message);
        assert_eq!(line["component"], "media_player");
        let said = facts(line);
        assert_eq!(
            (&said["speaker"], &said["ip"], &said["serial"]),
            (
                &json!("Den"),
                &json!("127.0.0.1"),
                &json!("00-00-00-00-00-00:0")
            )
        );
    }
    assert_eq!(facts(find("found a speaker"))["protocol_id"], "sonos");
    assert!(facts(find("telling the speaker"))["user_id"].is_string());

    // Whoever is behind sees that something is missing
    let size = "/admin/config/log.buffer_size_bytes";
    server
        .fails(400, "PUT", size, &admin, json!({"value": -1}))
        .await;
    server.ok("PUT", size, &admin, json!({"value": 500})).await;
    let page = get("?lo=0&hi=1").await;
    assert_eq!(page["lines"], json!([]));
    assert!(page["first_seq"].as_u64() > Some(1));
}
