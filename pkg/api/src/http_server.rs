use crate::api;
use crate::api::error::{ApiError, Refusal};
use crate::app::App;
use crate::context::Client;
use crate::log::{is_about_log, note};
use crate::model::LibraryId;
use axum::Router;
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{MatchedPath, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use http_body::{Frame, SizeHint};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{self, Poll, ready};
use std::time::Instant;
use tracing::field::Empty;
use tracing::{Instrument, Span};
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;
use uuid::Uuid;

#[derive(OpenApi)]
#[openapi(
    info(title = "amusic", description = "A music library built around works and recordings."),
    tags(
        (name = "System", description = "The server itself"),
        (name = "Login", description = "Logging in and out"),
        (name = "Me", description = "Your own account"),
        (name = "User", description = "People who can log in"),
        (name = "API key", description = "Keys for programs"),
        (name = "Setting", description = "How the server behaves"),
        (name = "Library", description = "Collections of music, each in a file of its own"),
        (name = "Media", description = "The music itself, for players"),
        (name = "Player", description = "Speakers and such, which play the music"),
    ),
    modifiers(&BearerAuth),
    security(("bearer" = [])),
)]
struct ApiDoc;

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let mut http = Http::new(HttpAuthScheme::Bearer);
        http.description = Some("A session token, or an API key".into());
        let components = openapi.components.get_or_insert_default();
        components.add_security_scheme("bearer", SecurityScheme::Http(http));
    }
}

fn routes() -> (Router<Arc<App>>, utoipa::openapi::OpenApi) {
    let mut openapi = ApiDoc::openapi();
    openapi.info.license = None; // utoipa fills in an empty one
    OpenApiRouter::with_openapi(openapi)
        .nest("/api", api::router())
        .split_for_parts()
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    routes().1
}

pub fn build_server(app: Arc<App>) -> Router {
    let (router, openapi) = routes();
    router
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", openapi))
        .fallback(async || ApiError::new(StatusCode::NOT_FOUND, "No such endpoint"))
        .layer(from_fn_with_state(app.clone(), api::guard_admin))
        .layer(from_fn_with_state(app.clone(), log_request))
        .with_state(app)
}

/// Around everything that a request does. What's empty comes later, from `Ctx::log_who` and `log::note`.
fn request_span(request: &Request, client: &Client) -> Span {
    let route = route(request);
    let parts = route.split('/').zip(request.uri().path().split('/'));
    let library_id = parts
        .filter(|(name, _)| *name == "{library_id}")
        .find_map(|(_, id)| id.parse::<LibraryId>().ok());
    let range = request.headers().get(header::RANGE);
    tracing::info_span!(
        "request",
        request_id = %Uuid::new_v4(),
        client_ip = client.ip,
        method = %request.method(),
        url = client.url,
        route,
        user_id = Empty,
        api_key_id = Empty,
        library_id = library_id.map(tracing::field::display),
        range = range.and_then(|range| range.to_str().ok()),
        content_range = Empty,
        track_id = Empty,
        format = Empty,
        transcode_cache = Empty,
        transcode_waited_ms = Empty,
    )
}

/// For a request whose library isn't in its path.
pub fn log_library(id: LibraryId) {
    note("library_id", tracing::field::display(id));
}

/// The path without what's in it, such as `/api/v1/library/{library_id}`.
fn route(request: &Request) -> &str {
    let route = request.extensions().get::<MatchedPath>();
    route.map_or(request.uri().path(), MatchedPath::as_str)
}

/// Finds out who is asking, and says what came of it.
async fn log_request(State(app): State<Arc<App>>, mut request: Request, next: Next) -> Response {
    let client = Client::of(&request, app.trusts_proxy());
    let span = request_span(&request, &client);
    if let Some(user_agent) = &client.user_agent {
        span.in_scope(|| tracing::trace!(user_agent, headers = ?request.headers().keys(), "asked"));
    }
    request.extensions_mut().insert(client);
    if is_about_log(route(&request)) {
        return next.run(request).instrument(span).await;
    }
    // Docker asks all the time
    let is_routine = route(&request) == "/api/v1/health";
    let mut answering = Answering {
        span: span.clone(),
        began: Instant::now(),
        answered: false,
    };
    let response = next.run(request).instrument(span.clone()).await;
    answering.answered = true;

    let range = response.headers().get(header::CONTENT_RANGE);
    if let Some(range) = range.and_then(|range| range.to_str().ok()) {
        span.record("content_range", range);
    }
    let status = response.status();
    let latency_ms = ms(answering.began);
    let error = response.extensions().get::<Refusal>();
    let error = error.map(|Refusal(error)| error.as_str());
    let status_code = status.as_u16();
    span.in_scope(|| {
        if is_routine && status.is_success() {
            tracing::debug!(status_code, latency_ms, "finished");
        } else {
            tracing::info!(status_code, latency_ms, error, "finished");
        }
    });
    let expected = response.headers().get(header::CONTENT_LENGTH);
    let expected = expected.and_then(|length| length.to_str().ok()?.parse().ok());
    response.map(|body| {
        Body::new(Sending {
            expected: expected.or(body.size_hint().exact()),
            body,
            span,
            began: Instant::now(),
            bytes: 0,
            ended: false,
        })
    })
}

fn ms(since: Instant) -> u64 {
    since.elapsed().as_millis() as u64
}

/// Says so if there's never a response.
struct Answering {
    span: Span,
    began: Instant,
    answered: bool,
}

impl Drop for Answering {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        let latency_ms = ms(self.began);
        self.span.in_scope(|| {
            if std::thread::panicking() {
                tracing::error!(latency_ms, "the request panicked");
            } else {
                tracing::info!(latency_ms, "whoever asked left before the response");
            }
        });
    }
}

/// A response on its way, in the span of its request.
struct Sending {
    body: Body,
    span: Span,
    began: Instant,
    bytes: u64,
    /// How many there should be, if that's known.
    expected: Option<u64>,
    ended: bool,
}

impl HttpBody for Sending {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut task::Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let this = self.get_mut();
        let _in_span = this.span.enter();
        let frame = ready!(Pin::new(&mut this.body).poll_frame(context));
        match &frame {
            Some(Ok(frame)) => this.bytes += frame.data_ref().map_or(0, |data| data.len() as u64),
            Some(Err(error)) => tracing::warn!(%error, "the response broke off"),
            None => this.ended = true,
        }
        Poll::Ready(frame)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        let (bytes, expected) = (self.bytes, self.expected);
        let all = self.ended || self.body.is_end_stream() || expected == Some(bytes);
        let took_ms = ms(self.began);
        self.span.in_scope(|| {
            if all {
                tracing::debug!(bytes, took_ms, "sent the response");
            } else {
                // Players and browsers do that whenever they have enough
                tracing::debug!(
                    bytes,
                    expected,
                    took_ms,
                    "whoever asked stopped reading the response"
                );
            }
        });
    }
}
