//! Pretend speakers on this computer, that behave as we saw real ones do.

use super::{QUEUE, soap};
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::net::TcpListener;

#[derive(Default, Clone)]
pub struct Fake {
    pub id: String,
    pub name: String,
    pub model: &'static str,
    pub address: Option<SocketAddr>,
    pub leader: usize,
    pub volume: u8,
    pub muted: bool,
    /// The address and the description of each file.
    pub queue: Vec<(String, String)>,
    pub uri: String,
    pub state: &'static str,
    /// From 1.
    pub track: usize,
    pub time: String,
    /// Changes with the queue.
    pub version: usize,
    /// Doesn't answer, like one that's asleep.
    pub silent: bool,
}

#[derive(Clone)]
pub struct House(Arc<Mutex<Inside>>);

pub struct Inside {
    pub speakers: Vec<Fake>,
    /// Every command that changes something: the speaker, and what it was told.
    pub log: Vec<String>,
    /// Fails the action with this name.
    pub broken: Option<&'static str>,
    /// How often each action was asked for, also those that change nothing.
    pub asked: HashMap<String, usize>,
    /// By the subscription's id: which speaker, the path of its service, and where to send events.
    pub subscribers: HashMap<String, (usize, String, String)>,
    /// How many there have ever been.
    pub subscriptions: usize,
}

impl House {
    /// Each plays by itself, and is stopped, with an empty queue and a volume of 10.
    pub async fn new(names: &[&str]) -> Self {
        let house = Self(Arc::new(Mutex::new(Inside {
            speakers: Vec::new(),
            log: Vec::new(),
            broken: None,
            asked: HashMap::new(),
            subscribers: HashMap::new(),
            subscriptions: 0,
        })));
        for (n, name) in names.iter().enumerate() {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            house.inside().speakers.push(Fake {
                id: format!("RINCON_{n}"),
                name: name.to_string(),
                address: listener.local_addr().ok(),
                leader: n,
                volume: 10,
                state: "STOPPED",
                model: "Sonos One",
                ..Fake::default()
            });
            let router = Router::new()
                .fallback(answer)
                .with_state((house.clone(), n));
            tokio::spawn(async move { axum::serve(listener, router).await });
        }
        house
    }

    pub fn inside(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap()
    }

    /// The address of the first one.
    pub fn host(&self) -> String {
        self.inside().speakers[0].address.unwrap().to_string()
    }

    /// The commands since the last time.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.inside().log)
    }
}

impl House {
    /// Sends an event to everyone who subscribed, with all there is to say. Real ones do that by
    /// themselves. Here, a test that changes something behind our back has to.
    pub fn tell(&self) {
        let inside = self.inside();
        for (n, path, callback) in inside.subscribers.values() {
            let body = inside.event(*n, path);
            let notify = reqwest::Method::from_bytes(b"NOTIFY").unwrap();
            let request = reqwest::Client::new().request(notify, callback).body(body);
            tokio::spawn(request.send());
        }
    }

    fn subscribe(&self, n: usize, method: &str, path: &str, headers: &HeaderMap) -> Response {
        let mut inside = self.inside();
        let known = headers
            .get("sid")
            .map(|id| id.to_str().unwrap().to_string());
        if method == "UNSUBSCRIBE" {
            inside.subscribers.remove(&known.unwrap());
            return StatusCode::OK.into_response();
        }
        let id = match known {
            Some(id) if inside.subscribers.contains_key(&id) => id,
            Some(_) => return StatusCode::PRECONDITION_FAILED.into_response(),
            None => {
                inside.subscriptions += 1;
                let id = format!("uuid:{}", inside.subscriptions);
                let callback = headers["callback"].to_str().unwrap();
                let callback = callback.trim_matches(['<', '>']).to_string();
                let subscriber = (n, path.to_string(), callback);
                inside.subscribers.insert(id.clone(), subscriber);
                drop(inside);
                self.tell();
                id
            }
        };
        [("sid", id)].into_response()
    }
}

async fn answer(
    State((house, n)): State<(House, usize)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Response {
    if house.inside().speakers[n].silent {
        std::future::pending::<()>().await;
    }
    if method == Method::GET {
        let model = house.inside().speakers[n].model;
        let about = format!("<root><device><modelName>{model}</modelName></device></root>");
        return about.into_response();
    }
    if method != Method::POST {
        return house.subscribe(n, method.as_str(), uri.path(), &headers);
    }
    let action = headers["soapaction"].to_str().unwrap();
    let action = action
        .trim_matches('"')
        .rsplit('#')
        .next()
        .unwrap()
        .to_string();
    let mut inside = house.inside();
    *inside.asked.entry(action.clone()).or_default() += 1;
    let done = if inside.broken == Some(&action) {
        None
    } else {
        inside.act(n, &action, &soap::parse(&body).unwrap())
    };
    let (status, inner) = match done {
        Some(values) => {
            let values = values
                .iter()
                .map(|(name, value)| format!("<{name}>{}</{name}>", soap::escape(value)));
            (StatusCode::OK, values.collect())
        }
        None => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "<errorCode>701</errorCode>".to_string(),
        ),
    };
    drop(inside);
    if !["Get", "Browse"]
        .iter()
        .any(|read| action.starts_with(read))
    {
        house.tell();
    }
    (status, format!("<Envelope><Body>{inner}</Body></Envelope>")).into_response()
}

type Values = Vec<(&'static str, String)>;

impl Inside {
    /// None if the speaker refuses.
    fn act(&mut self, n: usize, action: &str, args: &soap::Answer) -> Option<Values> {
        let arg = |name| args.get(name).unwrap_or_default();
        let number = |name| args.number(name).unwrap_or_default();
        let is_read = ["Get", "Browse"]
            .iter()
            .any(|read| action.starts_with(read));
        if !is_read {
            let what = ["DesiredVolume", "CurrentURI", "Target", "NumberOfURIs"]
                .iter()
                .find_map(|name| args.get(name));
            let what = what.map(|what| format!(" {what}")).unwrap_or_default();
            self.log
                .push(format!("{}: {action}{what}", self.speakers[n].name));
        }
        let leads = self.speakers[n].leader == n;
        let (topology, everyone) = (self.topology(), self.speakers.clone());
        let me = &mut self.speakers[n];
        let mut answer = Vec::new();
        match action {
            "GetZoneGroupState" => answer.push(("ZoneGroupState", topology)),
            "GetVolume" => answer.push(("CurrentVolume", me.volume.to_string())),
            "GetMute" => answer.push(("CurrentMute", u8::from(me.muted).to_string())),
            "SetVolume" => me.volume = number("DesiredVolume") as u8,
            "SetMute" => me.muted = arg("DesiredMute") == "1",
            "BecomeCoordinatorOfStandaloneGroup" => {
                let heir =
                    (0..everyone.len()).find(|other| *other != n && everyone[*other].leader == n);
                me.leader = n;
                if let Some(heir) = heir {
                    let queue = (me.queue.clone(), me.track, me.uri.clone());
                    let state = std::mem::replace(&mut me.state, "STOPPED");
                    for other in &mut self.speakers {
                        if other.leader == n && other.id != everyone[n].id {
                            other.leader = heir;
                        }
                    }
                    let heir = &mut self.speakers[heir];
                    (heir.queue, heir.track, heir.uri) = queue;
                    heir.state = state;
                }
            }
            "SetAVTransportURI" if arg("CurrentURI").starts_with("x-rincon:") => {
                let id = arg("CurrentURI").trim_start_matches("x-rincon:");
                me.leader = everyone.iter().position(|other| other.id == id)?;
                me.uri = arg("CurrentURI").into();
            }
            // The rest is only for leaders
            _ if !leads => return None,
            "SetAVTransportURI" => {
                me.uri = arg("CurrentURI").into();
                me.track = me.track.max(1);
            }
            "RemoveAllTracksFromQueue" => {
                me.queue.clear();
                me.version += 1;
                me.track = 0;
                me.state = "STOPPED";
            }
            "AddMultipleURIsToQueue" => {
                let end = "</DIDL-Lite>";
                let about = arg("EnqueuedURIsMetaData").split_inclusive(end);
                let new: Vec<_> = arg("EnqueuedURIs")
                    .split(' ')
                    .zip(about.map(str::trim))
                    .map(|(uri, about)| (uri.to_string(), about.to_string()))
                    .collect();
                if new.len() > 16 || new.len() != number("NumberOfURIs") {
                    return None;
                }
                let at = match number("DesiredFirstTrackNumberEnqueued") {
                    0 => me.queue.len(),
                    at => at - 1,
                };
                me.queue.splice(at..at, new);
                me.version += 1;
            }
            "SetPlayMode" | "SnapshotGroupVolume" => {}
            "Play" => me.state = "PLAYING",
            "Pause" => me.state = "PAUSED_PLAYBACK",
            "Stop" => me.state = "STOPPED",
            "Next" if me.track < me.queue.len() => me.track += 1,
            "Previous" if me.track > 1 => me.track -= 1,
            "Seek" if arg("Unit") == "REL_TIME" => me.time = arg("Target").into(),
            "Seek" if (1..=me.queue.len()).contains(&number("Target")) => {
                me.track = number("Target");
            }
            "SetGroupVolume" => {
                for speaker in self.speakers.iter_mut().filter(|other| other.leader == n) {
                    speaker.volume = number("DesiredVolume") as u8;
                }
            }
            "GetGroupVolume" => answer.push(("CurrentVolume", me.volume.to_string())),
            "GetTransportInfo" => answer.push(("CurrentTransportState", me.state.into())),
            "GetMediaInfo" => answer.push(("CurrentURI", me.uri.clone())),
            "GetCurrentTransportActions" => {
                let can = "Set, Stop, Pause, Play, X_DLNA_SeekTime, Next, X_DLNA_SeekTrackNr";
                answer.push(("Actions", can.into()));
            }
            "GetPositionInfo" => {
                let playing = me.queue.get(me.track.wrapping_sub(1));
                let playing = playing.filter(|_| me.uri.starts_with(QUEUE));
                answer.push(("Track", playing.map_or(0, |_| me.track).to_string()));
                if let Some((uri, about)) = playing {
                    answer.push(("TrackURI", uri.clone()));
                    answer.push(("TrackMetaData", about.clone()));
                    answer.push(("TrackDuration", "0:01:00".into()));
                }
                answer.push(("RelTime", me.time.clone()));
            }
            "Browse" => {
                let (from, limit) = (number("StartingIndex"), number("RequestedCount"));
                let page = me.queue.iter().skip(from).take(limit);
                let items = page.map(|(_, about)| {
                    let start = about.find("<item").unwrap();
                    &about[start..about.rfind("</DIDL-Lite>").unwrap()]
                });
                let items: String = items.collect();
                let about = "<DIDL-Lite xmlns:dc=\"dc\" xmlns:upnp=\"upnp\">";
                answer.push(("Result", format!("{about}{items}</DIDL-Lite>")));
                answer.push(("UpdateID", me.version.to_string()));
                answer.push(("TotalMatches", me.queue.len().to_string()));
            }
            _ => return None,
        }
        Some(answer)
    }

    fn event(&self, n: usize, path: &str) -> String {
        let me = &self.speakers[n];
        let wrap = |values: String| {
            let event = format!("<Event><InstanceID val=\"0\">{values}</InstanceID></Event>");
            format!("<LastChange>{}</LastChange>", soap::escape(&event))
        };
        let values = match path.split('/').rev().nth(1).unwrap() {
            // Real ones only say what changed
            "RenderingControl" => wrap(format!(
                "<Volume channel=\"Master\" val=\"{}\"/><Volume channel=\"LF\" val=\"100\"/>",
                me.volume
            )),
            "AVTransport" => wrap(format!(
                "<TransportState val=\"{}\"/><AVTransportURI val=\"{}\"/><AVTransportURIMetaData val=\"\"/>\
                 <CurrentTransportActions val=\"Play, Pause, Next, X_DLNA_SeekTime\"/>",
                me.state, me.uri
            )),
            "GroupRenderingControl" => format!("<GroupVolume>{}</GroupVolume>", me.volume),
            "ContentDirectory" => format!(
                "<ContainerUpdateIDs>Q:0,{}</ContainerUpdateIDs>",
                me.version
            ),
            "ZoneGroupTopology" => {
                let topology = soap::escape(&self.topology());
                format!("<ZoneGroupState>{topology}</ZoneGroupState>")
            }
            other => panic!("there's no service {other}"),
        };
        format!("<propertyset><property>{values}</property></propertyset>")
    }

    fn topology(&self) -> String {
        let mut groups = String::new();
        for (n, leader) in self.speakers.iter().enumerate() {
            if leader.leader != n {
                continue;
            }
            groups += &format!("<ZoneGroup Coordinator=\"{}\" ID=\"x\">", leader.id);
            for member in self.speakers.iter().filter(|member| member.leader == n) {
                let (id, name) = (&member.id, soap::escape(&member.name));
                let place = format!("http://{}/xml/device.xml", member.address.unwrap());
                groups += &format!(
                    "<ZoneGroupMember UUID=\"{id}\" ZoneName=\"{name}\" Location=\"{place}\"/>\
                     <ZoneGroupMember UUID=\"{id}_R\" ZoneName=\"{name}\" Location=\"{place}\" Invisible=\"1\"/>"
                );
            }
            groups += "</ZoneGroup>";
        }
        format!("<ZoneGroupState><ZoneGroups>{groups}</ZoneGroups></ZoneGroupState>")
    }
}
