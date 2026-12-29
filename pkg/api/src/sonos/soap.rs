//! What a speaker only does over its older interface. It takes XML over plain HTTP, and needs no login.

use super::{PORT, Queue};
use crate::error::{Error, Result};
use crate::player::{Battery, QueueEntry, QueueItem};
use anyhow::Context;
use reqwest::Url;
use roxmltree::{Document, Node};
use sinuous_client::PlayerId;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// A portable speaker can go away at any time.
const TIMEOUT: Duration = Duration::from_secs(5);

pub fn client() -> reqwest::Client {
    // The speakers are on this network, whatever proxy the rest goes through
    let client = reqwest::Client::builder().no_proxy().timeout(TIMEOUT);
    client.build().expect("there's nothing to go wrong")
}

/// Where the speaker with this socket takes SOAP. Pretend ones have a single port, without TLS.
pub fn url(socket: &Url) -> Url {
    let mut url = socket.clone();
    if url.scheme() == "wss" {
        let _ = url.set_port(Some(PORT));
    }
    let port = url.port();
    let _ = url.set_scheme("http");
    let _ = url.set_port(port);
    url
}

/// Returns the values in the response, by name.
pub async fn call(
    client: &reqwest::Client,
    speaker: &Url,
    action: &str,
    args: &[(&str, &str)],
) -> Result<HashMap<String, String>> {
    let (path, service, instance) = match action {
        "Browse" => (
            "/MediaServer/ContentDirectory/Control",
            "ContentDirectory",
            "",
        ),
        "GetZoneGroupState" => ("/ZoneGroupTopology/Control", "ZoneGroupTopology", ""),
        _ => (
            "/MediaRenderer/AVTransport/Control",
            "AVTransport",
            "<InstanceID>0</InstanceID>",
        ),
    };
    let service = format!("urn:schemas-upnp-org:service:{service}:1");
    let arg = |(name, value): &(&str, &str)| format!("<{name}>{}</{name}>", escape(value));
    let args: String = args.iter().map(arg).collect();
    let body = format!(
        "<?xml version=\"1.0\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{action} xmlns:u=\"{service}\">{instance}{args}</u:{action}></s:Body></s:Envelope>"
    );
    let mut url = speaker.clone();
    url.set_path(path);
    tracing::trace!(action, body, "asking the speaker");
    let began = Instant::now();
    let request = client
        .post(url)
        .header("content-type", "text/xml; charset=\"utf-8\"")
        .header("soapaction", format!("\"{service}#{action}\""))
        .body(body);
    let gone = |error: reqwest::Error| {
        let latency_ms = began.elapsed().as_millis() as u64;
        tracing::debug!(action, latency_ms, %error, "a speaker doesn't answer");
        Error::PlayerGone
    };
    let response = request.send().await.map_err(gone)?;
    let status = response.status();
    let text = response.text().await.map_err(gone)?;
    let latency_ms = began.elapsed().as_millis() as u64;
    tracing::debug!(
        action,
        latency_ms,
        status_code = status.as_u16(),
        bytes = text.len(),
        "the speaker answered"
    );
    tracing::trace!(action, text, "what it answered");
    let answer = parse(&text).with_context(|| format!("{action}: {status}"));
    if !status.is_success() {
        let code = answer
            .ok()
            .and_then(|mut answer| answer.remove("errorCode"));
        tracing::warn!(action, code, "a speaker refused");
        return Err(Error::PlayerRefused);
    }
    Ok(answer?)
}

/// Some of what's in a speaker's queue.
pub async fn queue(
    client: &reqwest::Client,
    speaker: &Url,
    from: usize,
    limit: usize,
) -> Result<Queue> {
    let args = [
        ("ObjectID", "Q:0"),
        ("BrowseFlag", "BrowseDirectChildren"),
        ("Filter", "*"),
        ("StartingIndex", &from.to_string()),
        ("RequestedCount", &limit.to_string()),
        ("SortCriteria", ""),
    ];
    let mut answer = call(client, speaker, "Browse", &args).await?;
    let mut take = |name| answer.remove(name).unwrap_or_default();
    Ok(Queue {
        entries: entries(&take("Result")).into(),
        total: take("TotalMatches").parse().unwrap_or(0),
        version: take("UpdateID"),
    })
}

/// A speaker that turned itself off to save its battery, as the others remember it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sleeper {
    pub id: PlayerId,
    pub name: String,
    /// Written as `00:00:00:00:00:00`.
    pub mac: String,
    pub address: SocketAddr,
    /// When it fell asleep.
    pub battery: Option<Battery>,
}

/// Those that this speaker knows to be asleep. The newer interface leaves them out.
pub async fn sleepers(client: &reqwest::Client, speaker: &Url) -> Result<Vec<Sleeper>> {
    let mut answer = call(client, speaker, "GetZoneGroupState", &[]).await?;
    let state = answer.remove("ZoneGroupState").unwrap_or_default();
    Ok(parse_sleepers(&state).context("GetZoneGroupState")?)
}

fn parse_sleepers(xml: &str) -> anyhow::Result<Vec<Sleeper>> {
    let document = Document::parse(xml)?;
    let sleeper = |device: Node| {
        let value = |name| device.attribute(name).map(String::from);
        let more = value("MoreInfo").unwrap_or_default();
        let more: HashMap<_, _> = more.split(',').filter_map(|v| v.split_once(':')).collect();
        let percent = more.get("BattPct").and_then(|percent| percent.parse().ok());
        Some(Sleeper {
            id: value("UUID")?.into(),
            name: value("ZoneName")?,
            mac: value("Mac")?,
            address: super::parse_address(&value("LastKnownIP")?)?,
            battery: percent.map(|percent: u8| Battery {
                percent: percent.min(100),
                charging: more.get("BattChg") == Some(&"CHARGING"),
            }),
        })
    };
    // Others were switched off, or left for another network
    let devices = document
        .descendants()
        .filter(|node| node.has_tag_name("Device") && node.attribute("Reason") == Some("sleeping"));
    Ok(devices.filter_map(sleeper).collect())
}

pub(super) fn parse(xml: &str) -> anyhow::Result<HashMap<String, String>> {
    let document = Document::parse(xml)?;
    let leaves = document
        .descendants()
        .filter(|node| node.is_element() && !node.children().any(|child| child.is_element()));
    Ok(leaves
        .map(|node| (node.tag_name().name().to_string(), text(node)))
        .collect())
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
        let seconds = ms.max(0) / 1000;
        let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
        format!(" duration=\"{hours}:{minutes:02}:{:02}\"", seconds % 60)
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

fn entries(xml: &str) -> Vec<QueueEntry> {
    let Ok(document) = Document::parse(xml) else {
        return Vec::new();
    };
    let items = document.root_element().children();
    let entry = |item: Node| {
        let child = |name| item.children().find(|node| node.tag_name().name() == name);
        let value = |name| child(name).map(text).filter(|text| !text.is_empty());
        let duration = child("res").and_then(|file| file.attribute("duration"));
        QueueEntry {
            url: value("res").unwrap_or_default(),
            title: value("title"),
            artist: value("creator"),
            album: value("album"),
            duration_ms: duration.and_then(parse_time),
        }
    };
    items.filter(|node| node.is_element()).map(entry).collect()
}

pub(super) fn parse_time(time: &str) -> Option<i64> {
    let time = time.split('.').next()?;
    let mut seconds = 0;
    for part in time.split(':') {
        seconds = seconds * 60 + part.parse::<i64>().ok()?;
    }
    Some(seconds * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn others_know_who_is_asleep() {
        let device = |rest: &str| {
            format!(
                "<Device UUID=\"RINCON_1\" ZoneName=\"Porch\" Mac=\"00:00:5E:00:53:01\" \
                 LastKnownIP=\"192.0.2.7\" {rest}/>"
            )
        };
        let asleep = device(
            "Reason=\"sleeping\" ModelInfo=\"S17\" LastSeenUTC=\"2026-01-02T03:04:05Z\" \
             MoreInfo=\"RawBattPct:45,BattPct:43,BattChg:NOT_CHARGING,BattTmp:23\" SWGen=\"2\"",
        );
        let off = device("Reason=\"powered off\"");
        let xml = format!(
            "<ZoneGroupState><ZoneGroups/><VanishedDevices>{asleep}{off}</VanishedDevices></ZoneGroupState>"
        );
        let porch = Sleeper {
            id: "RINCON_1".into(),
            name: "Porch".into(),
            mac: "00:00:5E:00:53:01".into(),
            address: "192.0.2.7:1400".parse().unwrap(),
            battery: Some(Battery {
                percent: 43,
                charging: false,
            }),
        };
        assert_eq!(parse_sleepers(&xml).unwrap(), [porch]);
        let nobody = "<ZoneGroupState><ZoneGroups/><VanishedDevices/></ZoneGroupState>";
        assert_eq!(parse_sleepers(nobody).unwrap(), []);
        assert!(parse_sleepers("").is_err());
    }
}
