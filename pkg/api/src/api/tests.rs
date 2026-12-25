use crate::app::App;
use crate::config::Config;
use crate::http_server;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::sync::Arc;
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
        let user = self.ok("POST", "/users", admin, body).await;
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
        let key = self.ok("POST", "/api-keys", token, body).await;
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
    let config = Config {
        listen: ([127, 0, 0, 1], 0).into(),
        app_dir: dir.path().into(),
        media_dir: "/nowhere".into(),
    };
    let app = App::new(config).await.unwrap();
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
        json!({"status": "unhealthy", "app_dir": "healthy", "media_dir": "unhealthy"})
    );
}

#[tokio::test]
async fn the_database_opens_again_but_not_if_it_is_newer() {
    let (server, token) = Server::with_admin().await;
    let config = server.app.config.clone();
    let again = App::new(config.clone()).await.unwrap();
    let router = http_server::build_server(again.clone());
    let again = Server {
        router,
        app: again,
        _dir: tempfile::tempdir().unwrap(),
    };
    assert_eq!(again.allowed(&token).await, permission(ALL));

    server.run("PRAGMA user_version = 999").await;
    let error = App::new(config).await.err().unwrap();
    assert!(format!("{error:#}").contains("newer version"), "{error:#}");
}

/// Whatever is added to the API has to ask for a login, unless the spec says it's public.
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
        "createSession",
        "firstTimeSetup",
        "getAuthMetadata",
        "getHealth",
        "getVersion",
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
    server.fails(500, "GET", "/me", &token, Value::Null).await;
    server.run("DELETE FROM config").await;

    server
        .run("UPDATE session SET expires_at = datetime('now', '-1 second')")
        .await;
    server.fails(401, "GET", "/me", &token, Value::Null).await;
    server.login("ada@example.com", PASSWORD).await;
    assert_eq!(server.sql("SELECT count(*) FROM session").await, 1);
}

#[tokio::test]
async fn a_new_password_ends_the_other_sessions() {
    let (server, here) = Server::with_admin().await;
    let elsewhere = server.login("ada@example.com", PASSWORD).await;
    let body =
        |current: &str| json!({"current_password": current, "new_password": "battery staple"});
    server
        .fails(403, "POST", "/me/password", &here, body("wrong"))
        .await;
    server
        .ok("POST", "/me/password", &here, body(PASSWORD))
        .await;
    server.ok("GET", "/me", &here, Value::Null).await;
    server
        .fails(401, "GET", "/me", &elsewhere, Value::Null)
        .await;
    let old = json!({"email": "ada@example.com", "password": PASSWORD});
    server.fails(401, "POST", "/auth/session", "", old).await;

    // An admin resetting someone's password ends all of them
    let (id, token) = server.add_user(&here, "bob", READ).await;
    let body = json!({"password": "something new"});
    server
        .ok("PATCH", &format!("/users/{id}"), &here, body)
        .await;
    server.fails(401, "GET", "/me", &token, Value::Null).await;
    server.login("bob@example.com", "something new").await;
}

#[tokio::test]
async fn admins_manage_users() {
    let (server, admin) = Server::with_admin().await;
    let (bob, bob_token) = server.add_user(&admin, "bob", READ).await;
    let path = format!("/users/{bob}");
    assert_eq!(server.allowed(&bob_token).await, permission(READ));

    for (method, path, body) in [
        ("GET", "/users/search", Value::Null),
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
        .fails(404, "GET", "/users/nonsense", &admin, Value::Null)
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
    let path = format!("/users/{}", me["id"].as_str().unwrap());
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
    assert_eq!(server.allowed(&admin).await, permission(ALL));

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

    let (bob, bob_token) = server.add_user(&admin, "bob", READ).await;
    let (key_id, key) = server.add_key(&bob_token, Some(&bob), ALL).await;
    assert_eq!(key.len(), 40);
    assert_eq!(server.allowed(&key).await, permission(READ));
    server
        .fails(403, "GET", "/users/search", &key, Value::Null)
        .await;

    let set = async |allowed| {
        let body = json!({"permission": permission(allowed)});
        server
            .ok("PATCH", &format!("/users/{bob}"), &admin, body)
            .await;
    };
    set(NONE).await;
    assert_eq!(server.allowed(&key).await, permission(NONE));
    set([true, false, false, false]).await;
    assert_eq!(server.allowed(&key).await, permission(ALL));
    let body = json!({"permission": permission(READ)});
    server
        .ok("PATCH", &format!("/api-keys/{key_id}"), &bob_token, body)
        .await;
    assert_eq!(server.allowed(&key).await, permission(READ));

    // Its keys and permissions go with a user
    server
        .ok("DELETE", &format!("/users/{bob}"), &admin, Value::Null)
        .await;
    server.fails(401, "GET", "/me", &key, Value::Null).await;
    assert_eq!(server.sql("SELECT count(*) FROM permission").await, 2);
}

#[tokio::test]
async fn users_manage_only_their_own_api_keys() {
    let (server, admin) = Server::with_admin().await;
    let (bob, bob_token) = server.add_user(&admin, "bob", READ).await;
    let (eve, eve_token) = server.add_user(&admin, "eve", READ).await;
    let (key_id, key) = server.add_key(&bob_token, Some(&bob), READ).await;
    let path = format!("/api-keys/{key_id}");

    for owner in [None, Some(&eve)] {
        let body = json!({"name": "key", "owner": owner, "permission": permission(READ)});
        server
            .fails(403, "POST", "/api-keys", &bob_token, body)
            .await;
    }
    let nobody = json!({"name": "key", "owner": "usr_00000000000000000000000000", "permission": permission(READ)});
    server.fails(400, "POST", "/api-keys", &admin, nobody).await;
    for (method, body) in [
        ("GET", Value::Null),
        ("PATCH", json!({"name": "x"})),
        ("DELETE", Value::Null),
    ] {
        server.fails(404, method, &path, &eve_token, body).await;
    }
    let count = async |token: &str| {
        let page = server
            .ok("GET", "/api-keys/search", token, Value::Null)
            .await;
        page["records"].as_array().unwrap().len()
    };
    assert_eq!(
        [
            count(&bob_token).await,
            count(&eve_token).await,
            count(&admin).await
        ],
        [1, 0, 1]
    );

    // A key can't make keys or change the password, even its owner's
    let body = json!({"name": "key", "owner": bob, "permission": permission(READ)});
    server.fails(403, "POST", "/api-keys", &key, body).await;
    let body = json!({"current_password": PASSWORD, "new_password": PASSWORD});
    server.fails(403, "POST", "/me/password", &key, body).await;

    // The key itself is shown only when it's made
    let shown = server.ok("GET", &path, &bob_token, Value::Null).await;
    assert_eq!(shown["hint"], key[..10]);
    assert!(!shown.to_string().contains(&key));

    server.ok("DELETE", &path, &bob_token, Value::Null).await;
    server.fails(401, "GET", "/me", &key, Value::Null).await;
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
        let path = format!("/users/search?limit=2{cursor}");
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
        .ok("GET", "/users/search?q=BOB", &admin, Value::Null)
        .await;
    assert_eq!(page["records"].as_array().unwrap().len(), 2);
    for bad in ["limit=0", "limit=201", "limit=x", "cursor=nonsense"] {
        let path = format!("/users/search?{bad}");
        server.fails(400, "GET", &path, &admin, Value::Null).await;
    }
}

#[tokio::test]
async fn admins_manage_libraries() {
    let (server, admin) = Server::with_admin().await;
    let ok = async |method, path: &str, body| server.ok(method, path, &admin, body).await;
    let mut ids = Vec::new();
    for name in ["One", "Two", "Three"] {
        let library = ok("POST", "/libraries", json!({"name": name})).await;
        assert_eq!(library["library"]["name"], name);
        assert_eq!(library["problem"], Value::Null);
        ids.push(library["id"].as_str().unwrap().to_string());
    }
    let one = format!("/libraries/{}", ids[0]);
    let renamed = ok("PATCH", &one, json!({"name": "First"})).await;
    assert_eq!(renamed["library"]["name"], "First");
    assert_eq!(ok("GET", &one, Value::Null).await, renamed);

    let first = ok("GET", "/libraries/search?limit=2", Value::Null).await;
    assert_eq!(first["records"][0]["id"], ids[2]);
    assert_eq!(first["records"].as_array().unwrap().len(), 2);
    let next = first["next_cursor"].as_str().unwrap();
    let next = format!("/libraries/search?limit=2&cursor={next}");
    let last = ok("GET", &next, Value::Null).await;
    assert_eq!(last["records"], json!([renamed]));
    assert_eq!(last["next_cursor"], Value::Null);
    let found = ok("GET", "/libraries/search?q=THR", Value::Null).await;
    assert_eq!(found["records"][0]["id"], ids[2]);
    assert_eq!(found["records"].as_array().unwrap().len(), 1);

    let fork = ok("POST", &format!("{one}/fork"), json!({"name": "Fork"})).await;
    assert_eq!(fork["library"]["forked_from"], ids[0]);
    let source = json!({"source": fork["id"]});
    let replaced = ok("POST", &format!("{one}/replace-with"), source).await;
    assert_eq!(replaced, renamed);
    ok("POST", "/libraries/refresh", Value::Null).await;
    ok("DELETE", &one, Value::Null).await;

    let fails = async |code, method, path: &str, body| {
        server.fails(code, method, path, &admin, body).await;
    };
    fails(404, "GET", &one, Value::Null).await;
    fails(404, "DELETE", &one, Value::Null).await;
    fails(404, "GET", "/libraries/..%2Famusic", Value::Null).await;
    fails(400, "POST", "/libraries", json!({"name": " "})).await;
    fails(400, "GET", "/libraries/search?cursor=x", Value::Null).await;
    fails(400, "GET", "/libraries/search?limit=0", Value::Null).await;
}
