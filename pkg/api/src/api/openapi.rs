//! The OpenAPI document: its front matter, security scheme, and the endpoints that serve it.

use std::sync::LazyLock;

use axum::http::header;
use axum::response::{IntoResponse, Response};
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityRequirement, SecurityScheme};
use utoipa::openapi::{Components, Info, OpenApi, Tag};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::ctx::Context;

const DESCRIPTION: &str = r#"A music library built around **compositions and recordings**, not albums.

## The model

There are **things**: pieces of music (**comps**, hierarchical: a work and its parts), recordings
(**recs**), **people** and **groups**, **tags**, and behind the scenes **spans** (a sample range of a
**media** file, in one rec, performing one comp) and media files. Every thing has a prefixed id
(`cmp_…`, `rec_…`, `psn_…`, `grp_…`, `tag_…`, `spn_…`, `med_…`), a name and an optional description.
People, groups and tags also have **handles**: short `lower_snake_case` names unique across every kind
(`mahler`, `vpo`, `string_quartet`). Extra handles are aliases.

Things connect three ways:

- **Links** are directed edges with a kind and a free-text label, read "on `kind` to":
  this comp `composed_by` this person; this rec `sung_by` that person "Brünnhilde (soprano)".
- **Tags** are boolean and curated. A tag has a category, may imply other tags, and is applied to a
  thing by a *tagging*.
- **Attributes** are `key=value` facts: `key=E minor`, `composed=1741`, `recorded=1987`.

One rule drives inheritance and search: **a thing knows about itself, the work it belongs to, the
recording it is part of, and the music it performs.** A movement carries its work's tags and links; a
rec carries those of the comps its spans perform. The `detail` object on a thing lists its
*effective* tags, attributes and links with `inherited` and `implied` flags saying where each came from.

## Search

`GET /api/search?q=…&kind=…` searches tags, links and attributes only. Terms are separated by spaces:

| term | meaning |
|---|---|
| `mahler` | linked to that thing, or is it / part of it / performs it (a handle or an id) |
| `concerto` | tagged with it, implications included (a tag's handle) |
| `key="E minor"` | attribute match (quote multi-word values); also `!=` `<` `>` `<=` `>=` |
| `composed>=1800` | numeric comparison on a numeric key |
| `-incomplete` | negation |

`wagner solti` finds recordings of Wagner conducted by Solti. Without `kind`, results are comps,
recs, people and groups.

## Authentication

Every endpoint except `POST /api/auth/token` and the OpenAPI document needs
`Authorization: Bearer <credential>`, where the credential is an API key from the server config or a
token from `POST /api/auth/token` (12-hour JWT). Each credential is `read` or `read_write`; a write
with a `read` credential is a 403. Errors are JSON: `{ "status": 404, "error": "no comp cmp_…" }`.

## Ordering

`sort_order` fields (a comp's position among its siblings, a span's place in its rec, a link's billing
order) are fractional-indexing strings that sort lexicographically, so an item can be inserted between
two others without renumbering anything."#;

/// The document's front matter. Paths are added by the router.
pub fn base() -> OpenApi {
    let mut info = Info::new("amusic", env!("CARGO_PKG_VERSION"));
    info.description = Some(DESCRIPTION.to_owned());
    let mut api = OpenApi::new(info, utoipa::openapi::Paths::new());
    api.tags = Some(
        [
            ("auth", "Tokens and who you are."),
            ("comps", "Pieces of music: works and their parts."),
            ("recs", "Recordings: one performance each, made of spans."),
            ("tags", "The tag vocabulary and its implications."),
            (
                "links",
                "Directed edges between things: credits, membership, arrangement.",
            ),
            ("attributes", "key=value facts on things."),
            (
                "nodes",
                "Anything by id or handle: lookup, detail, taggings, handles.",
            ),
            ("search", "The query language."),
            ("openapi", "This document."),
        ]
        .into_iter()
        .map(|(name, description)| {
            let mut tag = Tag::new(name);
            tag.description = Some(description.to_owned());
            tag
        })
        .collect(),
    );
    api
}

/// Add what applies to every path: the bearer scheme and the global requirement for it.
pub fn finish(api: &mut OpenApi) {
    let components = api.components.get_or_insert_with(Components::new);
    let mut scheme = Http::new(HttpAuthScheme::Bearer);
    scheme.bearer_format = Some("API key or JWT".into());
    scheme.description =
        Some("An API key from the server config, or a token from POST /api/auth/token.".into());
    components.add_security_scheme("bearer", SecurityScheme::Http(scheme));
    api.security = Some(vec![SecurityRequirement::new(
        "bearer",
        Vec::<String>::new(),
    )]);
}

static DOC: LazyLock<OpenApi> = LazyLock::new(super::openapi);

/// This document as JSON.
#[utoipa::path(get, path = "/openapi.json", tag = "openapi", responses((status = 200, description = "The OpenAPI 3.1 document", content_type = "application/json")), security(()))]
async fn openapi_json() -> Response {
    match DOC.to_pretty_json() {
        Ok(text) => ([(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// This document as YAML.
#[utoipa::path(get, path = "/openapi.yaml", tag = "openapi", responses((status = 200, description = "The OpenAPI 3.1 document", content_type = "application/yaml")), security(()))]
async fn openapi_yaml() -> Response {
    match DOC.to_yaml() {
        Ok(text) => ([(header::CONTENT_TYPE, "application/yaml")], text).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub fn router() -> OpenApiRouter<Context> {
    OpenApiRouter::new()
        .routes(routes!(openapi_json))
        .routes(routes!(openapi_yaml))
}
