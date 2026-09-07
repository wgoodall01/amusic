//! End-to-end tests over the router with an in-memory catalog.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::config::Config;
use crate::ctx::Context;
use crate::model::{Media, MediaId, Person, PersonId, Span, SpanId};

const RW: &str = "key-rw";
const RO: &str = "key-ro";

struct App {
    router: Router,
    ctx: Context,
}

impl App {
    async fn new() -> Self {
        let config = Config::parse(
            r#"
            [server]
            jwt_secret = "test"
            [[auth]]
            api_key = "key-rw"
            access = "read_write"
            [[auth]]
            api_key = "key-ro"
            access = "read"
            [[auth]]
            username = "dad"
            password = "pw"
            access = "read_write"
            [[auth]]
            username = "guest"
            password = "pw"
            access = "read"
            "#,
        )
        .unwrap();
        let ctx = Context::new_in_memory(config).await.unwrap();
        Self {
            router: super::router(ctx.clone()),
            ctx,
        }
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(format!("/api{path}"));
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        (status, value)
    }

    async fn rw(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call(method, path, Some(RW), body).await
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.rw(Method::GET, path, None).await
    }

    /// POST and insist on 201; returns the body.
    async fn create(&self, path: &str, body: Value) -> Value {
        let (status, v) = self.rw(Method::POST, path, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "POST {path}: {v}");
        v
    }

    async fn ok(&self, path: &str) -> Value {
        let (status, v) = self.get(path).await;
        assert_eq!(status, StatusCode::OK, "GET {path}: {v}");
        v
    }

    /// Things the API does not create yet: people and media files.
    async fn person(&self, name: &str, handle: &str) -> PersonId {
        let p = Person {
            id: PersonId::new(),
            name: name.into(),
            sort_name: None,
            description: None,
        };
        derepo::save(&p, &self.ctx).await.unwrap();
        self.create(
            &format!("/nodes/{}/handles", p.id),
            json!({ "handle": handle }),
        )
        .await;
        p.id
    }

    async fn media(&self, name: &str, duration: i64) -> MediaId {
        let m = Media {
            id: MediaId::new(),
            name: name.into(),
            kind: "audio".into(),
            location: None,
            sample_rate: Some(44_100),
            duration_samples: Some(duration),
            channels: Some(2),
            bit_depth: None,
            codec: Some("aac".into()),
            container: Some("m4a".into()),
            bit_rate: None,
            size_bytes: None,
            encoder_delay_samples: None,
            encoder_padding_samples: None,
            content_hash: None,
            description: None,
        };
        derepo::save(&m, &self.ctx).await.unwrap();
        m.id
    }

    async fn span(
        &self,
        rec: &str,
        sort: &str,
        media: MediaId,
        start: i64,
        end: Option<i64>,
        comp: Option<&str>,
    ) -> SpanId {
        let s = Span {
            id: SpanId::new(),
            rec_id: rec.parse().unwrap(),
            sort_order: sort.into(),
            media_id: media,
            start_sample: start,
            end_sample: end,
            comp_id: comp.map(|c| c.parse().unwrap()),
            name: None,
            description: None,
        };
        derepo::save(&s, &self.ctx).await.unwrap();
        s.id
    }
}

fn id(v: &Value) -> String {
    v["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no id in {v}"))
        .to_owned()
}

fn names(results: &Value) -> Vec<&str> {
    results
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect()
}

/// A small library: Mahler's Fifth in two movements with a key on the second, a tag
/// vocabulary with implications, Solti's recording of it on one file cut in two, credits and
/// attributes.
struct Library {
    symphony: String,
    movement1: String,
    movement2: String,
    rec: String,
    mahler: PersonId,
    solti: PersonId,
    media: MediaId,
    tag_symphony: String,
    tag_orchestra: String,
    tag_classical: String,
    tag_live: String,
}

async fn library(app: &App) -> Library {
    let symphony = id(&app
        .create("/comps", json!({ "name": "Symphony No. 5" }))
        .await);
    let movement1 = id(&app
        .create(
            "/comps",
            json!({ "parent_id": symphony, "sort_order": "a0", "name": "Trauermarsch" }),
        )
        .await);
    let movement2 = id(&app
        .create(
            "/comps",
            json!({ "parent_id": symphony, "sort_order": "a1", "name": "Stürmisch bewegt" }),
        )
        .await);
    let mahler = app.person("Gustav Mahler", "mahler").await;
    let solti = app.person("Georg Solti", "solti").await;

    let tag_symphony = id(&app
        .create("/tags", json!({ "handle": "symphony", "category": "form" }))
        .await["tag"]);
    let tag_orchestra = id(&app
        .create(
            "/tags",
            json!({ "handle": "orchestra", "category": "instrumentation" }),
        )
        .await["tag"]);
    let tag_classical = id(&app
        .create(
            "/tags",
            json!({ "handle": "classical", "category": "genre" }),
        )
        .await["tag"]);
    let tag_live = id(&app
        .create(
            "/tags",
            json!({ "handle": "live", "category": "performance" }),
        )
        .await["tag"]);
    for (a, b) in [
        (&tag_symphony, &tag_orchestra),
        (&tag_symphony, &tag_classical),
    ] {
        let (s, v) = app
            .rw(Method::PUT, &format!("/tags/{a}/implications/{b}"), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let (s, _) = app
        .rw(
            Method::PUT,
            &format!("/nodes/{symphony}/tags/symphony"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    app.create(
        "/links",
        json!({ "kind": "composed_by", "on_id": symphony, "to_id": mahler }),
    )
    .await;
    app.create(
        "/attributes",
        json!({ "node_id": symphony, "key": "key", "value": "C-sharp minor" }),
    )
    .await;
    app.create(
        "/attributes",
        json!({ "node_id": symphony, "key": "composed", "value": "1902" }),
    )
    .await;
    app.create(
        "/attributes",
        json!({ "node_id": movement2, "key": "key", "value": "A minor" }),
    )
    .await;

    let rec = id(&app
        .create("/recs", json!({ "name": "Solti / Chicago Symphony, 1970" }))
        .await);
    let media = app.media("Symphony No. 5 (complete)", 100_000_000).await;
    app.span(&rec, "a0", media, 0, Some(40_000_000), Some(&movement1))
        .await;
    app.span(&rec, "a1", media, 40_000_000, None, Some(&movement2))
        .await;
    app.create(
        "/links",
        json!({ "kind": "conducted_by", "on_id": rec, "to_id": solti }),
    )
    .await;
    app.create(
        "/attributes",
        json!({ "node_id": rec, "key": "recorded", "value": "1970" }),
    )
    .await;
    let (s, _) = app
        .rw(Method::PUT, &format!("/nodes/{rec}/tags/live"), None)
        .await;
    assert_eq!(s, StatusCode::OK);

    Library {
        symphony,
        movement1,
        movement2,
        rec,
        mahler,
        solti,
        media,
        tag_symphony,
        tag_orchestra,
        tag_classical,
        tag_live,
    }
}

// ---- auth -----------------------------------------------------------------------------

#[tokio::test]
async fn requests_need_a_bearer_credential() {
    let app = App::new().await;
    let (s, v) = app.call(Method::GET, "/tags", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["status"], 401);
    assert!(
        v["error"].as_str().unwrap().contains("Authorization"),
        "{v}"
    );
    let (s, _) = app.call(Method::GET, "/tags", Some("nope"), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, v) = app.call(Method::GET, "/tags", Some(RO), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

#[tokio::test]
async fn unauthorized_responses_carry_www_authenticate() {
    let app = App::new().await;
    let req = Request::builder()
        .uri("/api/tags")
        .body(Body::empty())
        .unwrap();
    let res = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(res.headers()[header::WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn read_only_credentials_cannot_write() {
    let app = App::new().await;
    let (s, v) = app
        .call(
            Method::POST,
            "/comps",
            Some(RO),
            Some(json!({ "name": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(
        v["error"],
        "create a comp: write access required, but this credential is read-only"
    );
    let (s, _) = app
        .call(
            Method::POST,
            "/tags",
            Some(RO),
            Some(json!({ "handle": "x", "category": "c" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = app
        .call(
            Method::DELETE,
            "/comps/cmp_00000000000000000000000000",
            Some(RO),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = app.call(Method::GET, "/auth/me", Some(RO), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v, json!({ "subject": "api_key", "access": "read" }));
}

#[tokio::test]
async fn passwords_become_tokens_that_work_as_bearers() {
    let app = App::new().await;
    let (s, v) = app
        .call(
            Method::POST,
            "/auth/token",
            None,
            Some(json!({ "username": "dad", "password": "wrong" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{v}");
    let (s, v) = app
        .call(
            Method::POST,
            "/auth/token",
            None,
            Some(json!({ "username": "dad", "password": "pw" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["token_type"], "Bearer");
    assert_eq!(v["access"], "read_write");
    let token = v["token"].as_str().unwrap().to_owned();
    let expires = chrono::DateTime::parse_from_rfc3339(v["expires_at"].as_str().unwrap()).unwrap();
    let ttl = expires.signed_duration_since(chrono::Utc::now());
    assert!(
        ttl > chrono::Duration::hours(11) && ttl <= chrono::Duration::hours(12),
        "{ttl}"
    );

    let (s, v) = app.call(Method::GET, "/auth/me", Some(&token), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v, json!({ "subject": "dad", "access": "read_write" }));
    let (s, _) = app
        .call(
            Method::POST,
            "/comps",
            Some(&token),
            Some(json!({ "name": "By token" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);

    let (_, v) = app
        .call(
            Method::POST,
            "/auth/token",
            None,
            Some(json!({ "username": "guest", "password": "pw" })),
        )
        .await;
    let guest = v["token"].as_str().unwrap().to_owned();
    let (s, _) = app
        .call(
            Method::POST,
            "/comps",
            Some(&guest),
            Some(json!({ "name": "By guest" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn openapi_is_public_in_both_formats() {
    let app = App::new().await;
    for (path, ct) in [
        ("/api/openapi.json", "application/json"),
        ("/api/openapi.yaml", "application/yaml"),
    ] {
        let req = Request::builder().uri(path).body(Body::empty()).unwrap();
        let res = app.router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{path}");
        assert_eq!(res.headers()[header::CONTENT_TYPE], ct);
        let text = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec())
            .unwrap();
        assert!(text.contains("/api/comps/{id}/full"), "{path}");
    }
    let doc = super::openapi();
    assert!(doc.paths.paths.contains_key("/api/search"));
    assert_eq!(doc.security.as_ref().unwrap().len(), 1);
}

// ---- comps ----------------------------------------------------------------------------

#[tokio::test]
async fn comp_crud_and_validation() {
    let app = App::new().await;
    let work = app
        .create(
            "/comps",
            json!({ "name": "  Kreisleriana ", "description": "Op. 16" }),
        )
        .await;
    assert!(id(&work).starts_with("cmp_"));
    assert_eq!(work["name"], "Kreisleriana");
    assert_eq!(work["parent_id"], Value::Null);
    let work_id = id(&work);
    assert_eq!(app.ok(&format!("/comps/{work_id}")).await, work);

    let (s, v) = app
        .rw(
            Method::POST,
            "/comps",
            Some(json!({ "name": "No. 1", "parent_id": work_id })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("sort_order"), "{v}");
    let (s, _) = app
        .rw(Method::POST, "/comps", Some(json!({ "name": "" })))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = app.rw(Method::POST, "/comps", Some(json!({ "name": "x", "parent_id": "cmp_00000000000000000000000000", "sort_order": "a0" }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");

    let part = app
        .create(
            "/comps",
            json!({ "name": "No. 1", "parent_id": work_id, "sort_order": "a0" }),
        )
        .await;
    let (s, v) = app
        .rw(
            Method::POST,
            "/comps",
            Some(json!({ "name": "Dup", "parent_id": work_id, "sort_order": "a0" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");

    // Update: rename, then try to make a cycle.
    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/comps/{work_id}"),
            Some(json!({ "name": "Kreisleriana, Op. 16" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["name"], "Kreisleriana, Op. 16");
    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/comps/{work_id}"),
            Some(json!({ "name": "K", "parent_id": id(&part), "sort_order": "a0" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    assert!(v["error"].as_str().unwrap().contains("cycle"));
    let (s, _) = app
        .rw(
            Method::PUT,
            &format!("/comps/{work_id}"),
            Some(json!({ "name": "K", "parent_id": work_id, "sort_order": "a0" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Delete cascades to parts.
    let (s, _) = app
        .rw(Method::DELETE, &format!("/comps/{work_id}"), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = app.get(&format!("/comps/{}", id(&part))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["status"], 404);
    let (s, _) = app
        .rw(Method::DELETE, &format!("/comps/{work_id}"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = app.get("/comps/rec_00000000000000000000000000").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn comp_full_has_tree_inheritance_and_recs() {
    let app = App::new().await;
    let lib = library(&app).await;

    let full = app.ok(&format!("/comps/{}/full", lib.symphony)).await;
    assert_eq!(full["comp"]["name"], "Symphony No. 5");
    assert_eq!(full["ancestors"], json!([]));
    assert_eq!(
        names(
            &full["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["comp"].clone())
                .collect()
        ),
        ["Trauermarsch", "Stürmisch bewegt"]
    );
    assert_eq!(full["children"][0]["children"], json!([]));

    // The work's own detail: asserted tag plus implied ones, own attributes, its link.
    let tags: Vec<(&str, bool, bool)> = full["detail"]["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["handle"].as_str().unwrap(),
                t["inherited"].as_bool().unwrap(),
                t["implied"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        tags,
        [
            ("symphony", false, false),
            ("classical", false, true),
            ("orchestra", false, true)
        ]
    );
    assert_eq!(full["detail"]["links"][0]["kind"], "composed_by");
    assert_eq!(full["detail"]["links"][0]["to"]["handle"], "mahler");
    assert_eq!(full["detail"]["links"][0]["inherited"], false);

    // A movement inherits the work's tags and link, and its own key wins over the work's.
    let m2 = &full["children"][1];
    assert!(
        m2["detail"]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["inherited"] == true)
    );
    assert_eq!(m2["detail"]["links"][0]["inherited"], true);
    assert_eq!(m2["detail"]["links"][0]["via"], lib.symphony);
    let props: Vec<(&str, &str, bool)> = m2["detail"]["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["key"].as_str().unwrap(),
                p["value"].as_str().unwrap(),
                p["inherited"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        props,
        [("composed", "1902", true), ("key", "A minor", false)]
    );
    let m1 = &full["children"][0];
    assert_eq!(m1["detail"]["attributes"][1]["value"], "C-sharp minor");
    assert_eq!(m1["detail"]["attributes"][1]["inherited"], true);

    // The rec, with both spans and the one media file.
    assert_eq!(full["recs"].as_array().unwrap().len(), 1);
    let rec = &full["recs"][0];
    assert_eq!(rec["rec"]["id"], lib.rec);
    assert_eq!(rec["spans"].as_array().unwrap().len(), 2);
    assert_eq!(rec["spans"][0]["span"]["comp_id"], lib.movement1);
    assert_eq!(rec["spans"][1]["span"]["end_sample"], Value::Null);
    assert_eq!(rec["media"].as_array().unwrap().len(), 1);
    assert_eq!(rec["media"][0]["id"], lib.media.to_string());
    // The rec knows about the symphony: its tags and composer come through the spans.
    let rec_tags: Vec<&str> = rec["detail"]["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["handle"].as_str().unwrap())
        .collect();
    assert_eq!(rec_tags, ["symphony", "classical", "orchestra", "live"]);
    let kinds: Vec<&str> = rec["detail"]["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["conducted_by", "composed_by"]);

    // A movement's /full: ancestors, and the same rec (its span performs this movement).
    let m1_full = app.ok(&format!("/comps/{}/full", lib.movement1)).await;
    assert_eq!(m1_full["ancestors"][0]["id"], lib.symphony);
    assert_eq!(m1_full["recs"].as_array().unwrap().len(), 1);

    // The symphony cannot go while the rec performs its movements.
    let (s, v) = app
        .rw(Method::DELETE, &format!("/comps/{}", lib.symphony), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("performed by 2 span(s)"),
        "{v}"
    );
    let (s, _) = app
        .rw(Method::DELETE, &format!("/comps/{}", lib.movement1), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let (s, _) = app.get("/comps/cmp_00000000000000000000000000/full").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// ---- recs -----------------------------------------------------------------------------

#[tokio::test]
async fn rec_crud_and_full() {
    let app = App::new().await;
    let lib = library(&app).await;

    let (s, _) = app
        .rw(Method::POST, "/recs", Some(json!({ "name": " " })))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let full = app.ok(&format!("/recs/{}/full", lib.rec)).await;
    assert_eq!(full["rec"]["name"], "Solti / Chicago Symphony, 1970");
    assert_eq!(full["spans"].as_array().unwrap().len(), 2);
    assert_eq!(full["spans"][0]["span"]["start_sample"], 0);
    assert_eq!(full["spans"][1]["span"]["start_sample"], 40_000_000);
    assert_eq!(full["media"][0]["duration_samples"], 100_000_000);
    assert_eq!(full["comps"].as_array().unwrap().len(), 1, "one root work");
    assert_eq!(full["comps"][0]["comp"]["id"], lib.symphony);
    assert_eq!(full["comps"][0]["children"].as_array().unwrap().len(), 2);
    assert_eq!(
        full["comps"][0]["detail"]["links"][0]["to"]["handle"],
        "mahler"
    );
    let props: Vec<&str> = full["detail"]["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        props,
        ["composed", "key", "key", "recorded"],
        "own, plus inherited from the work and the movements"
    );
    assert_eq!(full["detail"]["links"][0]["to"]["handle"], "solti");

    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/recs/{}", lib.rec),
            Some(json!({ "name": "Solti / CSO, 1970", "description": "Decca" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        app.ok(&format!("/recs/{}", lib.rec)).await["description"],
        "Decca"
    );

    // Deleting the rec takes its spans with it; then the symphony can go too.
    let (s, _) = app
        .rw(Method::DELETE, &format!("/recs/{}", lib.rec), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.get(&format!("/recs/{}/full", lib.rec)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let spans: i64 = app
        .ctx
        .call(|conn| conn.query_row("SELECT COUNT(*) FROM span", [], |r| r.get(0)))
        .await
        .unwrap();
    assert_eq!(spans, 0);
    assert_eq!(
        app.ok(&format!("/comps/{}/full", lib.symphony)).await["recs"],
        json!([])
    );
    let (s, _) = app
        .rw(Method::DELETE, &format!("/comps/{}", lib.symphony), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.get(&format!("/nodes/{}", lib.movement2)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Links and attributes of the deleted things are gone; the people remain.
    let links: i64 = app
        .ctx
        .call(|conn| conn.query_row("SELECT COUNT(*) FROM link", [], |r| r.get(0)))
        .await
        .unwrap();
    assert_eq!(links, 0);
    assert_eq!(app.ok("/nodes/mahler").await["id"], lib.mahler.to_string());
}

// ---- tags -----------------------------------------------------------------------------

#[tokio::test]
async fn tag_vocabulary() {
    let app = App::new().await;
    let t = app.create("/tags", json!({ "handle": "String Quartet", "category": "form", "description": "Work for string quartet" })).await;
    assert_eq!(t["handles"], json!(["string_quartet"]));
    assert_eq!(
        t["tag"]["name"], "string quartet",
        "name defaults to the handle with spaces"
    );
    assert_eq!(t["implies"], json!([]));
    let sq = id(&t["tag"]);

    let (s, v) = app
        .rw(
            Method::POST,
            "/tags",
            Some(json!({ "handle": "string_quartet", "category": "form" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("already taken by tag"),
        "{v}"
    );
    let (s, _) = app
        .rw(
            Method::POST,
            "/tags",
            Some(json!({ "handle": "???", "category": "form" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app
        .rw(
            Method::POST,
            "/tags",
            Some(json!({ "handle": "x", "category": " " })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let chamber = id(&app
        .create(
            "/tags",
            json!({ "handle": "chamber_music", "name": "chamber music", "category": "form" }),
        )
        .await["tag"]);
    let classical = id(&app
        .create(
            "/tags",
            json!({ "handle": "classical", "category": "genre" }),
        )
        .await["tag"]);
    for (a, b) in [(&sq, &chamber), (&chamber, &classical)] {
        let (s, v) = app
            .rw(Method::PUT, &format!("/tags/{a}/implications/{b}"), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["tag_id"], *a);
    }
    // Idempotent, and cycles or self-implications are refused.
    let (s, _) = app
        .rw(
            Method::PUT,
            &format!("/tags/{sq}/implications/{chamber}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/tags/{classical}/implications/{sq}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("cycle"), "{v}");
    let (s, _) = app
        .rw(Method::PUT, &format!("/tags/{sq}/implications/{sq}"), None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app
        .rw(
            Method::PUT,
            &format!("/tags/{sq}/implications/tag_00000000000000000000000000"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let full = app.ok(&format!("/tags/{chamber}")).await;
    assert_eq!(full["implies"][0]["id"], classical);
    assert_eq!(full["implied_by"][0]["id"], sq);

    let list = app.ok("/tags").await;
    assert_eq!(
        names(&list),
        ["chamber music", "string quartet", "classical"],
        "by category then name"
    );

    let (s, v) = app.rw(Method::PUT, &format!("/tags/{sq}"), Some(json!({ "name": "string quartet", "category": "form", "description": "Two violins, viola, cello" }))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["tag"]["description"], "Two violins, viola, cello");
    assert_eq!(v["handles"], json!(["string_quartet"]));

    // Aliases: an extra handle resolves to the same tag.
    app.create(
        &format!("/nodes/{sq}/handles"),
        json!({ "handle": "Streichquartett" }),
    )
    .await;
    assert_eq!(app.ok("/nodes/streichquartett").await["id"], sq);
    assert_eq!(
        app.ok(&format!("/tags/{sq}")).await["handles"],
        json!(["string_quartet", "streichquartett"])
    );

    // Apply the tag to a comp by handle; effective tags show the chain.
    let work = id(&app
        .create("/comps", json!({ "name": "Quartet in F" }))
        .await);
    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/nodes/{work}/tags/streichquartett"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["tag_id"], sq);
    let tagging_id = id(&v);
    let (s, v) = app
        .rw(Method::PUT, &format!("/nodes/{work}/tags/{sq}"), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(id(&v), tagging_id, "tagging twice returns the same tagging");
    let tags = app.ok(&format!("/nodes/{work}/tags")).await;
    let chain: Vec<(&str, bool, &str)> = tags
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["handle"].as_str().unwrap(),
                t["implied"].as_bool().unwrap(),
                t["via"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        chain,
        [
            ("chamber_music", true, sq.as_str()),
            ("string_quartet", false, sq.as_str()),
            ("classical", true, sq.as_str())
        ]
    );
    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/nodes/{work}/tags/mahler_no_such"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, v) = app
        .rw(Method::PUT, &format!("/nodes/{work}/tags/{work}"), None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");

    // In use: cannot delete. Untag, then the implication still holds it. Then it can go.
    let (s, v) = app.rw(Method::DELETE, &format!("/tags/{sq}"), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let (s, _) = app
        .rw(
            Method::DELETE,
            &format!("/nodes/{work}/tags/chamber_music"),
            None,
        )
        .await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "implied tags are not directly applied"
    );
    let (s, _) = app
        .rw(
            Method::DELETE,
            &format!("/nodes/{work}/tags/string_quartet"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(app.ok(&format!("/nodes/{work}/tags")).await, json!([]));
    let (s, _) = app.rw(Method::DELETE, &format!("/tags/{sq}"), None).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = app
        .rw(
            Method::DELETE,
            &format!("/tags/{sq}/implications/{chamber}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app
        .rw(
            Method::DELETE,
            &format!("/tags/{sq}/implications/{chamber}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = app.rw(Method::DELETE, &format!("/tags/{sq}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.get("/nodes/string_quartet").await;
    assert_eq!(s, StatusCode::NOT_FOUND, "handles go with the tag");
}

// ---- links ----------------------------------------------------------------------------

#[tokio::test]
async fn link_crud() {
    let app = App::new().await;
    let lib = library(&app).await;
    let nilsson = app.person("Birgit Nilsson", "nilsson").await;

    let l = app.create("/links", json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": nilsson, "label": " Brünnhilde (soprano) " })).await;
    assert_eq!(l["link"]["label"], "Brünnhilde (soprano)");
    assert_eq!(l["on"]["kind"], "rec");
    assert_eq!(l["to"]["handle"], "nilsson");
    let link_id = id(&l["link"]);
    assert_eq!(app.ok(&format!("/links/{link_id}")).await, l);

    // Same kind, ends and label: refused. A different label: a different link.
    let (s, v) = app.rw(Method::POST, "/links", Some(json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": nilsson, "label": "Brünnhilde (soprano)" }))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    app.create(
        "/links",
        json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": nilsson, "label": "Isolde" }),
    )
    .await;
    let (s, _) = app
        .rw(
            Method::POST,
            "/links",
            Some(json!({ "kind": "conducted_by", "on_id": lib.rec, "to_id": lib.solti })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "the library already has that link");

    let (s, v) = app
        .rw(
            Method::POST,
            "/links",
            Some(json!({ "kind": "Sung By", "on_id": lib.rec, "to_id": nilsson })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, _) = app
        .rw(
            Method::POST,
            "/links",
            Some(json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": lib.rec })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = app.rw(Method::POST, "/links", Some(json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": "psn_00000000000000000000000000" }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, _) = app
        .rw(
            Method::POST,
            "/links",
            Some(json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": "not-an-id" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (s, v) = app.rw(Method::PUT, &format!("/links/{link_id}"), Some(json!({ "kind": "sung_by", "on_id": lib.rec, "to_id": nilsson, "label": "Brünnhilde", "sort_order": "a0" }))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["link"]["sort_order"], "a0");

    // Seen from the rec: own links first, then the inherited composer.
    let links = app.ok(&format!("/nodes/{}/links", lib.rec)).await;
    let seen: Vec<(&str, &str, bool)> = links
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["kind"].as_str().unwrap(),
                l["to"]["handle"].as_str().unwrap(),
                l["inherited"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("conducted_by", "solti", false),
            ("sung_by", "nilsson", false),
            ("sung_by", "nilsson", false),
            ("composed_by", "mahler", true)
        ]
    );
    // Seen from Mahler: the link is incoming.
    let links = app.ok(&format!("/nodes/{}/links", lib.mahler)).await;
    assert_eq!(links[0]["outgoing"], false);
    assert_eq!(links[0]["on"]["id"], lib.symphony);

    let (s, _) = app
        .rw(Method::DELETE, &format!("/links/{link_id}"), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app
        .rw(Method::DELETE, &format!("/links/{link_id}"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// ---- attributes -----------------------------------------------------------------------

#[tokio::test]
async fn attribute_crud() {
    let app = App::new().await;
    let lib = library(&app).await;

    let p = app
        .create(
            "/attributes",
            json!({ "node_id": lib.rec, "key": "label", "value": " Decca " }),
        )
        .await;
    assert_eq!(p["value"], "Decca");
    let (s, v) = app
        .rw(
            Method::POST,
            "/attributes",
            Some(json!({ "node_id": lib.rec, "key": "label", "value": "Decca" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    app.create(
        "/attributes",
        json!({ "node_id": lib.rec, "key": "label", "value": "London" }),
    )
    .await;
    let (s, _) = app
        .rw(
            Method::POST,
            "/attributes",
            Some(json!({ "node_id": lib.rec, "key": "Label", "value": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app
        .rw(
            Method::POST,
            "/attributes",
            Some(json!({ "node_id": lib.rec, "key": "label", "value": "" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app.rw(Method::POST, "/attributes", Some(json!({ "node_id": "rec_00000000000000000000000000", "key": "label", "value": "x" }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let pid = id(&p);
    assert_eq!(app.ok(&format!("/attributes/{pid}")).await, p);
    let (s, v) = app
        .rw(
            Method::PUT,
            &format!("/attributes/{pid}"),
            Some(json!({ "node_id": lib.rec, "key": "label", "value": "Decca Legends" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    let props = app.ok(&format!("/nodes/{}/attributes", lib.rec)).await;
    let seen: Vec<(&str, &str, bool)> = props
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["key"].as_str().unwrap(),
                p["value"].as_str().unwrap(),
                p["inherited"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("composed", "1902", true),
            ("key", "A minor", true),
            ("key", "C-sharp minor", true),
            ("label", "Decca Legends", false),
            ("label", "London", false),
            ("recorded", "1970", false)
        ]
    );

    let (s, _) = app
        .rw(Method::DELETE, &format!("/attributes/{pid}"), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.get(&format!("/attributes/{pid}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// ---- nodes and handles ----------------------------------------------------------------

#[tokio::test]
async fn node_lookup_and_handles() {
    let app = App::new().await;
    let lib = library(&app).await;

    let n = app.ok("/nodes/Mahler").await;
    assert_eq!(
        n,
        json!({ "id": lib.mahler.to_string(), "kind": "person", "name": "Gustav Mahler", "handle": "mahler" })
    );
    assert_eq!(
        app.ok(&format!("/nodes/{}", lib.symphony)).await["kind"],
        "comp"
    );
    let (s, _) = app.get("/nodes/nobody").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let h = app
        .create(
            &format!("/nodes/{}/handles", lib.mahler),
            json!({ "handle": "Mahler, Gustav" }),
        )
        .await;
    assert_eq!(h["handle"], "mahler_gustav");
    assert_eq!(
        app.ok("/nodes/mahler_gustav").await["handle"],
        "mahler",
        "the first handle is the one shown"
    );
    let (s, v) = app
        .rw(
            Method::POST,
            &format!("/nodes/{}/handles", lib.solti),
            Some(json!({ "handle": "mahler" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(
        v["error"].as_str().unwrap().contains("Gustav Mahler"),
        "{v}"
    );
    let (s, _) = app
        .rw(
            Method::POST,
            &format!("/nodes/{}/handles", lib.mahler),
            Some(json!({ "handle": "mahler" })),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::CREATED,
        "giving a thing a handle it already has is fine"
    );
    let (s, _) = app
        .rw(
            Method::POST,
            "/nodes/psn_00000000000000000000000000/handles",
            Some(json!({ "handle": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, _) = app
        .rw(
            Method::DELETE,
            &format!("/nodes/{}/handles/mahler_gustav", lib.mahler),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.get("/nodes/mahler_gustav").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = app
        .rw(
            Method::DELETE,
            &format!("/nodes/{}/handles/mahler_gustav", lib.mahler),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let detail = app.ok(&format!("/nodes/{}/detail", lib.mahler)).await;
    assert_eq!(detail["handles"], json!(["mahler"]));
    assert_eq!(detail["links"][0]["kind"], "composed_by");
    let (s, _) = app
        .get("/nodes/psn_00000000000000000000000000/detail")
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let _ = (
        lib.tag_symphony,
        lib.tag_orchestra,
        lib.tag_classical,
        lib.tag_live,
    );
}

// ---- search ---------------------------------------------------------------------------

#[tokio::test]
async fn search_follows_the_knows_about_rule() {
    let app = App::new().await;
    let lib = library(&app).await;
    let brahms = app.person("Johannes Brahms", "brahms").await;
    let other = id(&app
        .create("/comps", json!({ "name": "Symphony No. 4" }))
        .await);
    app.create(
        "/links",
        json!({ "kind": "composed_by", "on_id": other, "to_id": brahms }),
    )
    .await;
    let (s, _) = app
        .rw(Method::PUT, &format!("/nodes/{other}/tags/symphony"), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    app.create(
        "/attributes",
        json!({ "node_id": other, "key": "composed", "value": "1885" }),
    )
    .await;
    app.create(
        "/attributes",
        json!({ "node_id": other, "key": "key", "value": "E minor" }),
    )
    .await;

    let results = |v: &Value| -> Vec<String> {
        v["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                format!(
                    "{}:{}",
                    r["kind"].as_str().unwrap(),
                    r["name"].as_str().unwrap()
                )
            })
            .collect()
    };

    // A person: the work linked to them, its parts, the rec performing it, and the person
    // (who knows about themself).
    let v = app.ok("/search?q=mahler").await;
    assert_eq!(
        results(&v),
        [
            "comp:Stürmisch bewegt",
            "comp:Symphony No. 5",
            "comp:Trauermarsch",
            "person:Gustav Mahler",
            "rec:Solti / Chicago Symphony, 1970"
        ]
    );
    assert_eq!(
        v["clauses"][0],
        json!({ "kind": "thing", "term": "mahler", "negate": false })
    );
    // Two people: only the rec knows about both.
    assert_eq!(
        results(&app.ok("/search?q=mahler%20solti").await),
        ["rec:Solti / Chicago Symphony, 1970"]
    );
    // A tag, through implication and inheritance; kind restricts.
    assert_eq!(
        results(&app.ok("/search?q=orchestra").await),
        [
            "comp:Stürmisch bewegt",
            "comp:Symphony No. 4",
            "comp:Symphony No. 5",
            "comp:Trauermarsch",
            "rec:Solti / Chicago Symphony, 1970"
        ]
    );
    assert_eq!(
        results(&app.ok("/search?q=orchestra&kind=rec").await),
        ["rec:Solti / Chicago Symphony, 1970"]
    );
    assert_eq!(
        results(&app.ok("/search?q=orchestra&kind=comp").await).len(),
        4,
        "movements carry their work's tags"
    );
    assert_eq!(
        results(&app.ok("/search?q=orchestra%20-mahler&kind=comp").await),
        ["comp:Symphony No. 4"]
    );
    // Attributes: text with quotes and case-insensitively, numeric comparison, inheritance.
    assert_eq!(
        results(&app.ok("/search?q=key%3D%22e%20minor%22").await),
        ["comp:Symphony No. 4"]
    );
    assert_eq!(
        results(&app.ok("/search?q=composed%3E%3D1900").await),
        [
            "comp:Stürmisch bewegt",
            "comp:Symphony No. 5",
            "comp:Trauermarsch",
            "rec:Solti / Chicago Symphony, 1970"
        ]
    );
    assert_eq!(
        results(&app.ok("/search?q=composed%3C1900&kind=comp").await),
        ["comp:Symphony No. 4"]
    );
    assert_eq!(
        results(&app.ok("/search?q=recorded%3D1970").await),
        ["rec:Solti / Chicago Symphony, 1970"]
    );
    // The movement's own key wins: searching the work's key does not find the second movement.
    let v = app
        .ok("/search?q=key%3D%22C-sharp%20minor%22&kind=comp")
        .await;
    let found: Vec<&str> = v["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(found, [lib.symphony.as_str(), lib.movement1.as_str()]);
    // A tag on the rec only.
    assert_eq!(
        results(&app.ok("/search?q=live").await),
        ["rec:Solti / Chicago Symphony, 1970"]
    );
    assert_eq!(
        results(&app.ok("/search?q=symphony%20-live&kind=rec").await),
        Vec::<String>::new()
    );
    // Ids work as terms too.
    assert_eq!(
        results(
            &app.ok(&format!("/search?q={}&kind=rec", lib.movement2))
                .await
        ),
        ["rec:Solti / Chicago Symphony, 1970"]
    );

    let (s, v) = app.get("/search?q=nobody").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"], "unknown handle: nobody");
    let (s, _) = app.get("/search?q=%20").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app.get("/search?q=mahler&kind=album").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app.call(Method::GET, "/search?q=mahler", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}
