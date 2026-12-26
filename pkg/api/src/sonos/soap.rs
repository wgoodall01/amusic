//! Asking a speaker for something. It takes XML over plain HTTP, and needs no login.

use crate::error::{Error, Result};
use crate::player::{QueueEntry, QueueItem};
use anyhow::Context;
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

/// A portable speaker can go away at any time.
const TIMEOUT: Duration = Duration::from_secs(5);

/// How speakers say that something has no value.
const NONE: &str = "NOT_IMPLEMENTED";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    AvTransport,
    ContentDirectory,
    GroupRenderingControl,
    RenderingControl,
    ZoneGroupTopology,
}

impl Service {
    fn name(self) -> &'static str {
        match self {
            Self::AvTransport => "AVTransport",
            Self::ContentDirectory => "ContentDirectory",
            Self::GroupRenderingControl => "GroupRenderingControl",
            Self::RenderingControl => "RenderingControl",
            Self::ZoneGroupTopology => "ZoneGroupTopology",
        }
    }

    /// Where to tell it something.
    pub fn control(self) -> String {
        format!("{}/Control", self.path())
    }

    /// Where to subscribe to what it does.
    pub fn events(self) -> String {
        format!("{}/Event", self.path())
    }

    fn path(self) -> String {
        let folder = match self {
            Self::AvTransport | Self::GroupRenderingControl | Self::RenderingControl => {
                "/MediaRenderer"
            }
            Self::ContentDirectory => "/MediaServer",
            Self::ZoneGroupTopology => "",
        };
        format!("{folder}/{}", self.name())
    }

    /// These are about one of a device's instances. A speaker only has number 0.
    fn has_instances(self) -> bool {
        !matches!(self, Self::ContentDirectory | Self::ZoneGroupTopology)
    }
}

/// The values in a response, by name.
pub struct Answer(HashMap<String, String>);

impl Answer {
    /// None if it's absent, empty, or says that it has no value.
    pub fn get(&self, name: &str) -> Option<&str> {
        let value = self.0.get(name)?.as_str();
        (!value.is_empty() && value != NONE).then_some(value)
    }

    /// Also if it's empty.
    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub fn number(&self, name: &str) -> Option<usize> {
        self.get(name)?.parse().ok()
    }
}

pub struct Client(reqwest::Client);

impl Client {
    pub fn new() -> Self {
        // The speakers are on this network, whatever proxy the rest goes through
        let client = reqwest::Client::builder().no_proxy().timeout(TIMEOUT);
        Self(client.build().expect("there's nothing to go wrong"))
    }

    pub async fn call(
        &self,
        speaker: SocketAddr,
        service: Service,
        action: &str,
        args: &[(&str, &str)],
    ) -> Result<Answer> {
        let name = service.name();
        let mut body = format!(
            "<?xml version=\"1.0\"?>\
             <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
             <u:{action} xmlns:u=\"urn:schemas-upnp-org:service:{name}:1\">"
        );
        if service.has_instances() {
            body += "<InstanceID>0</InstanceID>";
        }
        for (arg, value) in args {
            body += &format!("<{arg}>{}</{arg}>", escape(value));
        }
        body += &format!("</u:{action}></s:Body></s:Envelope>");
        let request = self
            .0
            .post(format!("http://{speaker}{}", service.control()))
            .header("content-type", "text/xml; charset=\"utf-8\"")
            .header(
                "soapaction",
                format!("\"urn:schemas-upnp-org:service:{name}:1#{action}\""),
            )
            .body(body);
        let gone = |error: reqwest::Error| {
            tracing::debug!(%speaker, action, %error, "a speaker doesn't answer");
            Error::PlayerGone
        };
        let response = request.send().await.map_err(gone)?;
        let status = response.status();
        let text = response.text().await.map_err(gone)?;
        let answer = parse(&text).with_context(|| format!("{action} from {speaker}: {status}"));
        if !status.is_success() {
            let code = answer.ok();
            let code = code
                .as_ref()
                .and_then(|a| a.get("errorCode"))
                .unwrap_or("none");
            tracing::warn!(%speaker, action, code, "a speaker refused");
            return Err(Error::PlayerRefused);
        }
        Ok(answer?)
    }
}

impl Client {
    /// What Sonos sells it as: "Sonos Move". None if it doesn't say.
    pub async fn model(&self, speaker: SocketAddr) -> Result<Option<String>> {
        let url = format!("http://{speaker}/xml/device_description.xml");
        let response = self.0.get(url).send().await;
        let text = response.map_err(|_| Error::PlayerGone)?.text().await;
        let text = text.map_err(|_| Error::PlayerGone)?;
        let model = Document::parse(&text).ok().and_then(|document| {
            let mut all = document.descendants();
            let model = all.find(|node| node.tag_name().name() == "modelName")?;
            model.text().map(String::from)
        });
        Ok(model)
    }
}

/// For `Client::subscribe`.
pub enum Subscribe<'a> {
    /// The speaker sends events to this address.
    To(&'a str),
    /// Keeps the subscription with this id for longer.
    Renew(&'a str),
}

impl Client {
    /// Returns the subscription's id. The speaker sends an event right away, and then one for each
    /// change, until `seconds` have passed.
    pub async fn subscribe(
        &self,
        speaker: SocketAddr,
        service: Service,
        what: Subscribe<'_>,
        seconds: u64,
    ) -> Result<String> {
        let request = self
            .request("SUBSCRIBE", speaker, service)
            .header("timeout", format!("Second-{seconds}"));
        let request = match what {
            Subscribe::To(url) => request
                .header("callback", format!("<{url}>"))
                .header("nt", "upnp:event"),
            Subscribe::Renew(id) => request.header("sid", id),
        };
        let response = request.send().await.map_err(|_| Error::PlayerGone)?;
        let id = response.headers().get("sid");
        let id = id.and_then(|id| id.to_str().ok()).map(String::from);
        id.filter(|_| response.status().is_success())
            .ok_or(Error::PlayerRefused)
    }

    pub async fn unsubscribe(&self, speaker: SocketAddr, service: Service, id: &str) {
        let request = self.request("UNSUBSCRIBE", speaker, service);
        // Otherwise it ends by itself
        let _ = request.header("sid", id).send().await;
    }

    fn request(
        &self,
        method: &str,
        speaker: SocketAddr,
        service: Service,
    ) -> reqwest::RequestBuilder {
        let method = reqwest::Method::from_bytes(method.as_bytes()).expect("it's a valid name");
        let url = format!("http://{speaker}{}", service.events());
        self.0.request(method, url)
    }
}

/// What changed, by name. An event may be about only some of a service's values.
pub fn parse_event(xml: &str) -> anyhow::Result<Answer> {
    let event = parse(xml)?;
    // Some services wrap theirs in another document, which has values of each channel, such as the
    // left speaker of a pair
    let Some(change) = event.get("LastChange") else {
        return Ok(event);
    };
    let document = Document::parse(change)?;
    let values = document.descendants().filter_map(|node| {
        let is_main = node
            .attribute("channel")
            .is_none_or(|channel| channel == "Master");
        let value = node.attribute("val").filter(|_| is_main)?;
        Some((node.tag_name().name().to_string(), value.to_string()))
    });
    Ok(Answer(values.collect()))
}

pub(super) fn parse(xml: &str) -> anyhow::Result<Answer> {
    let document = Document::parse(xml)?;
    let leaves = document
        .descendants()
        .filter(|node| node.is_element() && !node.children().any(|child| child.is_element()));
    let values = leaves.map(|node| (node.tag_name().name().to_string(), text(node)));
    Ok(Answer(values.collect()))
}

fn text(node: Node) -> String {
    node.text().unwrap_or_default().to_string()
}

pub(super) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped += "&amp;",
            '<' => escaped += "&lt;",
            '>' => escaped += "&gt;",
            '"' => escaped += "&quot;",
            '\'' => escaped += "&apos;",
            // XML can't have these, even escaped
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => escaped.push(c),
        }
    }
    escaped
}

/// What a speaker wants to know about a file, for its own app to show.
pub fn describe(item: &QueueItem, url: &str) -> String {
    let duration = item.duration_ms.map_or(String::new(), |ms| {
        format!(" duration=\"{}\"", format_time(ms))
    });
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\">\
         <item id=\"-1\" parentID=\"-1\" restricted=\"true\">\
         <res protocolInfo=\"http-get:*:{}:*\"{duration}>{}</res>\
         <dc:title>{}</dc:title><dc:creator>{}</dc:creator><upnp:album>{}</upnp:album>\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class></item></DIDL-Lite>",
        item.mime,
        escape(url),
        escape(&item.title),
        escape(&item.artist),
        escape(&item.album),
    )
}

/// What a speaker says about files, or whatever else it plays.
pub fn descriptions(xml: &str) -> Vec<QueueEntry> {
    let Ok(document) = Document::parse(xml) else {
        return Vec::new();
    };
    let items = document
        .root_element()
        .children()
        .filter(|node| node.is_element());
    let entry = |item: Node| {
        let child = |name| {
            let found = item.children().find(|node| node.tag_name().name() == name);
            found.map(text).filter(|text| !text.is_empty())
        };
        let file = item.children().find(|node| node.tag_name().name() == "res");
        // Radio has what's on now here, and mostly the address of the stream as its title
        let stream = child("streamContent");
        QueueEntry {
            url: file.map(text).unwrap_or_default(),
            title: stream.or_else(|| child("title")),
            artist: child("creator"),
            album: child("album"),
            duration_ms: file
                .and_then(|file| file.attribute("duration"))
                .and_then(parse_time),
        }
    };
    items.map(entry).collect()
}

pub fn format_time(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub fn parse_time(time: &str) -> Option<i64> {
    let time = time.split('.').next()?;
    let mut seconds = 0;
    for part in time.split(':') {
        seconds = seconds * 60 + part.parse::<i64>().ok()?;
    }
    Some(seconds * 1000)
}
