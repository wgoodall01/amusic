//! What the server logs: the newest lines are in memory, for admins to read in the app, and all of them
//! go to files.
//!
//! `LogBuffer` is a layer of `tracing`, so it gets what's printed, with all its fields and those of the
//! spans around it. Never put a password, a token or a key in either.

pub mod files;

use chrono::{DateTime, Utc};
use files::{Limits, Writer};
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::collections::VecDeque;
use std::fmt::Debug;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;
use tokio::sync::watch;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Span, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::{LookupSpan, Scope};
use utoipa::ToSchema;
use uuid::Uuid;

/// What it gets, unless `RUST_LOG` says otherwise. More than what's printed: whoever reads it can choose.
pub const DEFAULT_FILTER: &str = "info,sinuous_client=warn,api=debug";
/// What's printed, unless `RUST_LOG` says otherwise.
pub const DEFAULT_PRINTED: &str = "info,sinuous_client=warn";
/// Until the setting `log.buffer_size_bytes` is read.
pub const DEFAULT_SIZE: usize = 1024 * 1024;
/// How long the disk has for the last lines, when the server stops.
const PATIENCE: Duration = Duration::from_secs(2);

/// The spans that get a line of their own when they start, "started", and its level.
const STARTS: [(&str, LogLevel); 3] = [
    ("request", LogLevel::Debug),
    ("media_player", LogLevel::Info),
    ("speaker", LogLevel::Info),
];

/// Logs what should never happen, and what somebody has to know about at once: `error!`, but worse. `tracing`
/// has nothing above that, so it's a field, which `LogBuffer` makes a level of.
#[macro_export]
macro_rules! fatal {
    ($($said:tt)*) => { tracing::error!(fatal = true, $($said)*) };
}

/// Adds to what's known about the current request, for one of the fields in `http_server.rs` that are empty at
/// first.
pub fn note(field: &str, value: impl tracing::Value) {
    Span::current().record(field, value);
}

/// Whether a request is about the log. Those aren't logged, or reading it would add to it, and there'd
/// always be more to read.
pub fn is_about_log(route: &str) -> bool {
    route.starts_with("/api/v1/admin/log")
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogLine {
    /// A new one each time the server starts.
    pub boot_id: Uuid,
    /// Counts from 0 since then, without gaps.
    #[schema(example = 42)]
    pub seq: u64,
    pub time: DateTime<Utc>,
    pub level: LogLevel,
    pub component: LogComponent,
    /// The code that said it.
    #[schema(example = "api::sonos::monitor")]
    pub target: String,
    pub message: String,
    /// What it says besides the message.
    #[schema(value_type = std::collections::HashMap<String, Value>)]
    pub fields: Map<String, Value>,
    /// What was going on, from the outside in.
    pub spans: Vec<LogSpan>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogSpan {
    #[schema(example = "request")]
    pub name: &'static str,
    #[schema(value_type = std::collections::HashMap<String, Value>)]
    pub fields: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// It should never happen. Tell whoever looks after the server.
    Fatal,
    Error,
    Warn,
    Info,
    Debug,
}

impl From<tracing::Level> for LogLevel {
    fn from(level: tracing::Level) -> Self {
        match level {
            tracing::Level::ERROR => Self::Error,
            tracing::Level::WARN => Self::Warn,
            tracing::Level::INFO => Self::Info,
            // We don't get any at `TRACE`
            tracing::Level::DEBUG | tracing::Level::TRACE => Self::Debug,
        }
    }
}

/// What a line is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogComponent {
    /// Starting, stopping, settings, users, and everything else.
    Server,
    /// Speakers and such, and requests about them.
    MediaPlayer,
    /// Requests for music files, and converting those.
    ApiMedia,
    /// Libraries and what's in them, and requests about those.
    ApiMetadata,
}

impl LogComponent {
    /// By what was asked for, or else by the code that said it.
    fn of(target: &str, spans: &[LogSpan]) -> Self {
        let request = spans.iter().find(|span| span.name == "request");
        let route = request.and_then(|span| span.fields.get("route")?.as_str());
        let route = route.unwrap_or_default();
        let is_route = |paths: &[&str]| paths.iter().any(|path| route.starts_with(path));
        let is_from = |modules: &[&str]| {
            modules.iter().any(|module| {
                let rest = target.strip_prefix(module);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
            })
        };
        if is_route(&["/api/v1/media/"])
            || is_from(&["api::transcode", "api::media_file", "api::service::media"])
        {
            Self::ApiMedia
        } else if is_route(&[
            "/api/v1/player",
            "/api/v1/tracks_to_play",
            "/api/v1/admin/media_player",
        ]) || is_from(&[
            "api::sonos",
            "api::player",
            "api::service::player",
            "sinuous_client",
        ]) {
            Self::MediaPlayer
        } else if is_route(&["/api/v1/library", "/api/v1/admin/library"])
            || is_from(&["api::libraries", "api::service::library"])
        {
            Self::ApiMetadata
        } else {
            Self::Server
        }
    }
}

/// Which lines there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct LogRange {
    /// Of the server as it runs now. With a new one, `seq` begins at 0 again.
    pub boot_id: Uuid,
    /// The oldest line that's still here. Those before it were dropped.
    pub first_seq: u64,
    /// What the next line will have. If it's `first_seq`, there are none.
    pub next_seq: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogPage {
    #[serde(flatten)]
    pub range: LogRange,
    #[schema(value_type = Vec<LogLine>)]
    pub lines: Vec<Box<RawValue>>,
}

/// Every copy is the same buffer.
#[derive(Clone)]
pub struct LogBuffer(Arc<Shared>);

struct Shared {
    boot_id: Uuid,
    held: Mutex<Held>,
    /// The `next_seq`.
    bell: watch::Sender<u64>,
}

struct Held {
    /// As JSON, so that we know how big they are.
    lines: VecDeque<Box<RawValue>>,
    next_seq: u64,
    bytes: usize,
    max_bytes: usize,
    disk: Disk,
    /// Only ever one, or two would write to the same file.
    writer: Option<Writer>,
}

enum Disk {
    /// We don't know yet where to write, or whether to.
    Waiting,
    Off,
    On,
}

impl Held {
    fn first_seq(&self) -> u64 {
        self.next_seq - self.lines.len() as u64
    }

    fn trim(&mut self) {
        while self.bytes > self.max_bytes {
            let Some(oldest) = self.lines.pop_front() else {
                break;
            };
            self.bytes -= oldest.get().len();
        }
    }
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self(Arc::new(Shared {
            boot_id: Uuid::new_v4(),
            held: Mutex::new(Held {
                lines: VecDeque::new(),
                next_seq: 0,
                bytes: 0,
                max_bytes: DEFAULT_SIZE,
                disk: Disk::Waiting,
                writer: None,
            }),
            bell: watch::Sender::new(0),
        }))
    }
}

impl LogBuffer {
    // Nothing in here may log: that would come back here, and wait for itself
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn range_of(&self, held: &Held) -> LogRange {
        LogRange {
            boot_id: self.0.boot_id,
            first_seq: held.first_seq(),
            next_seq: held.next_seq,
        }
    }

    pub fn range(&self) -> LogRange {
        self.range_of(&self.held())
    }

    /// Those that are still here, from `lo` up to but not including `hi`.
    pub fn page(&self, lo: u64, hi: Option<u64>) -> LogPage {
        let held = self.held();
        let range = self.range_of(&held);
        let place =
            |seq: u64| (seq.clamp(range.first_seq, range.next_seq) - range.first_seq) as usize;
        let from = place(lo);
        let to = hi.map_or(held.lines.len(), place).max(from);
        LogPage {
            range,
            lines: held.lines.range(from..to).cloned().collect(),
        }
    }

    /// Rings when there's a new line, with its `next_seq`.
    pub fn watch(&self) -> watch::Receiver<u64> {
        self.0.bell.subscribe()
    }

    /// Drops the oldest lines at once if they're too much.
    pub fn set_max_bytes(&self, max_bytes: usize) {
        let mut held = self.held();
        held.max_bytes = max_bytes;
        held.trim();
    }

    /// Writes everything to files in `dir` from now on, and the first time, also what there is already. Or
    /// with `None`, stops that.
    pub fn set_files(&self, dir: PathBuf, limits: Option<Limits>) -> io::Result<()> {
        let mut held = self.held();
        let Held {
            lines,
            disk,
            writer,
            ..
        } = &mut *held;
        let Some(limits) = limits else {
            *disk = Disk::Off;
            return Ok(());
        };
        let writer = match writer {
            Some(writer) => {
                writer.set_limits(limits);
                writer
            }
            None => writer.insert(Writer::new(dir, limits)?),
        };
        if let Disk::Waiting = disk {
            lines.iter().for_each(|line| writer.write(line.clone()));
        }
        *disk = Disk::On;
        Ok(())
    }

    /// Finishes the files, at the very end. What's logged after that isn't in them.
    pub fn close(&self) {
        let writer = self.held().writer.take();
        if let Some(writer) = writer {
            writer.close(PATIENCE);
        }
    }

    fn say(
        &self,
        about: &Metadata,
        level: LogLevel,
        message: String,
        fields: Fields,
        spans: Vec<LogSpan>,
    ) {
        self.add(LogLine {
            boot_id: self.0.boot_id,
            seq: 0,
            time: Utc::now(),
            level,
            component: LogComponent::of(about.target(), &spans),
            target: about.target().into(),
            message,
            fields: fields.0,
            spans,
        });
    }

    /// Logs a panic. Not with `fatal!`, since that also prints, and a panic in there would end the server at once.
    pub fn panicked(&self, message: String, location: String) {
        // It may be in the middle of adding a line, and we'd wait for ourselves
        if let Err(TryLockError::WouldBlock) = self.0.held.try_lock() {
            return;
        }
        self.add(LogLine {
            boot_id: self.0.boot_id,
            seq: 0,
            time: Utc::now(),
            level: LogLevel::Fatal,
            component: LogComponent::Server,
            target: "panic".into(),
            message: format!("the code panicked: {message}"),
            fields: Map::from_iter([("location".into(), location.into())]),
            spans: Vec::new(),
        });
    }

    fn add(&self, mut line: LogLine) {
        let mut held = self.held();
        line.seq = held.next_seq;
        let Ok(json) = serde_json::value::to_raw_value(&line) else {
            return;
        };
        held.next_seq += 1;
        held.bytes += json.get().len();
        if let (Disk::On, Some(writer)) = (&held.disk, &held.writer) {
            writer.write(json.clone());
        }
        held.lines.push_back(json);
        held.trim();
        // While it's still locked, so that it never goes back
        self.0.bell.send_replace(held.next_seq);
    }
}

#[cfg(test)]
impl LogBuffer {
    /// Gets what this thread logs, until the guard is dropped.
    pub fn test_listen(&self) -> tracing::subscriber::DefaultGuard {
        use tracing_subscriber::filter::LevelFilter;
        use tracing_subscriber::layer::SubscriberExt;
        // While there's only one, tracing asks whichever thread comes first whether a line matters to
        // anybody. In other tests it doesn't, and then we wouldn't get it either.
        static ANOTHER: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
        ANOTHER.get_or_init(|| tracing::Dispatch::new(tracing_subscriber::registry()));
        let subscriber = tracing_subscriber::registry().with(LevelFilter::INFO);
        tracing::subscriber::set_default(subscriber.with(self.clone()))
    }
}

/// What a span knows, kept with it.
struct SpanFields(Fields);

/// From the outside in.
fn known<'a, S: LookupSpan<'a>>(around: Option<Scope<'a, S>>) -> Vec<LogSpan> {
    let spans = around.into_iter().flat_map(|scope| scope.from_root());
    let spans = spans.map(|span| {
        let extensions = span.extensions();
        let fields = extensions.get().map(|SpanFields(fields)| fields.0.clone());
        LogSpan {
            name: span.name(),
            fields: fields.unwrap_or_default(),
        }
    });
    spans.collect()
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for LogBuffer {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        let route = fields.0.get("route").and_then(Value::as_str);
        let start = STARTS
            .iter()
            .find(|(name, _)| *name == attributes.metadata().name())
            .filter(|_| !route.is_some_and(is_about_log));
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanFields(fields));
            if let Some((_, level)) = start {
                let spans = known(Some(span.scope()));
                self.say(
                    attributes.metadata(),
                    *level,
                    "started".into(),
                    Fields::default(),
                    spans,
                );
            }
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(SpanFields(fields)) = span.extensions_mut().get_mut()
        {
            values.record(fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        let message = match fields.0.remove("message") {
            Some(Value::String(message)) => message,
            _ => String::new(),
        };
        let spans = known(ctx.event_scope(event));
        let level = match fields.0.remove("fatal") {
            Some(Value::Bool(true)) => LogLevel::Fatal,
            _ => (*event.metadata().level()).into(),
        };
        self.say(event.metadata(), level, message, fields, spans);
    }
}

#[derive(Default)]
struct Fields(Map<String, Value>);

impl Fields {
    fn set(&mut self, field: &Field, value: impl Into<Value>) {
        self.0.insert(field.name().into(), value.into());
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.set(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field, value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.set(field, value);
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.set(field, value);
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.set(field, value);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.set(field, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn logged(what: impl FnOnce(&LogBuffer)) -> (LogBuffer, Vec<Value>) {
        let logs = LogBuffer::default();
        let _listening = logs.test_listen();
        what(&logs);
        let lines = read(&logs, 0, None);
        (logs, lines)
    }

    fn read(logs: &LogBuffer, lo: u64, hi: Option<u64>) -> Vec<Value> {
        let lines = logs.page(lo, hi).lines;
        let lines = lines.iter().map(|line| serde_json::from_str(line.get()));
        lines.collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn a_line_has_its_fields_and_those_around_it() {
        let (_, lines) = logged(|_| {
            let request =
                tracing::info_span!("request", route = "/x", user = tracing::field::Empty);
            let _in_request = request.enter();
            request.record("user", "ada");
            let _inside = tracing::info_span!("inside", n = 3).entered();
            tracing::warn!(target: "api::sonos::monitor", done = true, name = %"Den", "it {}", "works");
        });
        // Only some spans say that they start, with what they know by then
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["message"], "started");
        let spans = json!([{"name": "request", "fields": {"route": "/x"}}]);
        assert_eq!(lines[0]["spans"], spans);
        let line = &lines[1];
        assert_eq!((&line["seq"], &line["level"]), (&json!(1), &json!("warn")));
        assert_eq!(line["component"], "media_player");
        assert_eq!(line["message"], "it works");
        assert_eq!(line["fields"], json!({"done": true, "name": "Den"}));
        let spans = json!([
            {"name": "request", "fields": {"route": "/x", "user": "ada"}},
            {"name": "inside", "fields": {"n": 3}},
        ]);
        assert_eq!(line["spans"], spans);
    }

    #[test]
    fn a_line_is_about_what_was_asked_for() {
        for (route, target, component) in [
            (
                "/api/v1/media/{library_id}/{track_id}/{name}",
                "api::http_server",
                "api_media",
            ),
            (
                "/api/v1/library/{library_id}/work/search",
                "api::db",
                "api_metadata",
            ),
            (
                "/api/v1/admin/library/{library_id}/fork",
                "api::http_server",
                "api_metadata",
            ),
            (
                "/api/v1/player/{player_id}/play",
                "api::http_server",
                "media_player",
            ),
            ("/api/v1/me", "api::http_server", "server"),
            ("", "api::transcode", "api_media"),
            ("", "api::libraries", "api_metadata"),
            ("", "sinuous_client::socket", "media_player"),
            ("", "api::app", "server"),
        ] {
            let request = LogSpan {
                name: "request",
                fields: Map::from_iter([("route".into(), route.into())]),
            };
            let found = LogComponent::of(target, &[request]);
            assert_eq!(json!(found), component, "{route} {target}");
        }
    }

    #[test]
    fn some_lines_have_a_level_of_their_own() {
        let (logs, lines) = logged(|_| {
            crate::fatal!(size = 3, "oh no");
            let _request = tracing::info_span!("request", route = "/x").entered();
            let _speaker = tracing::info_span!("speaker").entered();
        });
        let level = |line: &Value| line["level"].as_str().unwrap().to_string();
        assert_eq!(
            Vec::from_iter(lines.iter().map(level)),
            ["fatal", "debug", "info"]
        );
        assert_eq!(lines[0]["fields"], json!({"size": 3}));
        logs.panicked("why".into(), "a.rs:1".into());
        assert_eq!(level(&read(&logs, 3, None)[0]), "fatal");
    }

    #[test]
    fn the_oldest_lines_go_first() {
        let (logs, lines) = logged(|logs| {
            tracing::info!("line 0");
            let size = logs.held().bytes;
            // They're all the same size, or a byte or two more
            logs.set_max_bytes(size * 3 + 20);
            for n in 1..10 {
                tracing::info!("line {n}");
            }
        });
        let seqs =
            |lines: Vec<Value>| Vec::from_iter(lines.iter().map(|l| l["seq"].as_u64().unwrap()));
        assert_eq!(seqs(lines), [7, 8, 9]);
        let range = logs.range();
        assert_eq!((range.first_seq, range.next_seq), (7, 10));
        assert_eq!(*logs.watch().borrow(), 10);
        assert_eq!(seqs(read(&logs, 8, Some(9))), [8]);
        assert_eq!(seqs(read(&logs, 0, Some(8))), [7]);
        for (lo, hi) in [(10, None), (99, Some(100)), (9, Some(3)), (0, Some(5))] {
            assert_eq!(seqs(read(&logs, lo, hi)), [0; 0], "{lo} {hi:?}");
        }
        logs.set_max_bytes(0);
        let range = logs.range();
        assert_eq!((range.first_seq, range.next_seq), (10, 10));
    }

    #[test]
    fn files_have_everything_since_the_start_until_they_are_off() {
        let dir = tempfile::tempdir().unwrap();
        let set = |logs: &LogBuffer, on: bool| {
            let limits = on.then_some(Limits {
                max_file_size: 100_000,
                max_files: 1,
            });
            logs.set_files(dir.path().into(), limits).unwrap();
        };
        logged(|logs| {
            tracing::info!("before");
            set(logs, true);
            tracing::info!("on");
            set(logs, false);
            tracing::info!("off");
            set(logs, true);
            tracing::info!("on again");
            logs.close();
            tracing::info!("closed");
        });
        let text = std::fs::read_to_string(dir.path().join("amusic.log")).unwrap();
        let lines = text
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let messages = lines.map(|line| line["message"].as_str().unwrap().to_string());
        assert_eq!(Vec::from_iter(messages), ["before", "on", "on again"]);
    }
}
