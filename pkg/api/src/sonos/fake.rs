//! Pretend speakers on this computer, that behave as we saw real ones do.

use super::soap;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc;
use tokio_util::sync::{CancellationToken, DropGuard};

#[derive(Default, Clone)]
pub struct Fake {
    pub id: String,
    pub name: String,
    pub model: &'static str,
    pub address: Option<SocketAddr>,
    pub leader: usize,
    /// How many groups it has led. Each has another id.
    pub groups: usize,
    pub volume: u8,
    pub muted: bool,
    /// Percent, and whether it's charging.
    pub battery: (u8, bool),
    /// The address and the description of each file.
    pub queue: Vec<(String, String)>,
    pub tv: bool,
    /// As in `PLAYBACK_STATE_IDLE`.
    pub state: &'static str,
    /// From 1.
    pub track: usize,
    /// Changes with the queue.
    pub version: usize,
    /// It left the network. The others say that it's asleep if it's a portable one, or else that it's off.
    pub asleep: bool,
    /// How many packets it takes no notice of before it wakes up.
    pub deaf: usize,
    /// It doesn't answer, though the others haven't noticed.
    pub lost: bool,
    /// It only knows itself, and says nothing of the others.
    pub confused: bool,
}

#[derive(Clone)]
pub struct House(Arc<Mutex<Inside>>);

#[derive(Default)]
pub struct Inside {
    pub speakers: Vec<Fake>,
    /// Every command that changes something: the speaker, and what it was told.
    pub log: Vec<String>,
    /// Fails the action with this name.
    pub broken: Option<&'static str>,
    /// How often each thing was asked for, also those that change nothing.
    pub asked: HashMap<String, usize>,
    /// Everyone who's connected.
    pub sockets: Vec<Socket>,
}

pub struct Socket {
    pub speaker: usize,
    /// A namespace, and the id of the group or player, if it's about one. With what we last said.
    pub subscribed: HashMap<(String, String), Value>,
    out: mpsc::UnboundedSender<Message>,
    /// The speaker hangs up without this.
    _open: DropGuard,
}

impl Fake {
    fn answers(&self) -> bool {
        !self.asleep && !self.lost
    }
}

impl House {
    /// Each plays by itself, and is stopped, with an empty queue and a volume of 10.
    pub async fn new(names: &[&str]) -> Self {
        let house = Self(Arc::default());
        for (n, name) in names.iter().enumerate() {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            house.inside().speakers.push(Fake {
                id: format!("RINCON_{n}"),
                name: name.to_string(),
                address: listener.local_addr().ok(),
                leader: n,
                volume: 10,
                state: "IDLE",
                model: "One",
                ..Fake::default()
            });
            // As if it were its network card
            let card = UdpSocket::bind(listener.local_addr().unwrap())
                .await
                .unwrap();
            tokio::spawn(house.clone().sleep(n, card));
            let router = Router::new()
                .route("/websocket/api", any(connect))
                .fallback(answer)
                .with_state((house.clone(), n));
            tokio::spawn(async move { axum::serve(listener, router).await });
        }
        house
    }

    async fn sleep(self, n: usize, card: UdpSocket) {
        let mut packet = [0; 200];
        while let Ok(length) = card.recv(&mut packet).await {
            let address = [0, 0, 0, 0, 0, n as u8].repeat(16);
            if packet[..length] != [vec![255; 6], address].concat() {
                continue;
            }
            self.change(n, |me| match me.deaf {
                0 => me.asleep = false,
                _ => me.deaf -= 1,
            });
        }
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

    /// Changes something at the speaker itself, or with another app.
    pub fn change(&self, n: usize, change: impl FnOnce(&mut Fake)) {
        let mut inside = self.inside();
        change(&mut inside.speakers[n]);
        inside.tell();
    }
}

async fn connect(State((house, n)): State<(House, usize)>, upgrade: WebSocketUpgrade) -> Response {
    if !house.inside().speakers[n].answers() {
        return StatusCode::NOT_FOUND.into_response();
    }
    upgrade
        .protocols(["v1.api.smartspeaker.audio"])
        .on_upgrade(move |socket| talk(house, n, socket))
}

async fn talk(house: House, n: usize, mut socket: WebSocket) {
    let (out, mut wanted) = mpsc::unbounded_channel();
    let hung_up = CancellationToken::new();
    house.inside().sockets.push(Socket {
        speaker: n,
        subscribed: HashMap::new(),
        out: out.clone(),
        _open: hung_up.clone().drop_guard(),
    });
    loop {
        tokio::select! {
            () = hung_up.cancelled() => break,
            Some(message) = wanted.recv() => {
                if socket.send(message).await.is_err() { break }
            }
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => {
                    let [header, body]: [Value; 2] = serde_json::from_str(&text).unwrap();
                    let mut inside = house.inside();
                    if hung_up.is_cancelled() { break }
                    if !inside.speakers[n].answers() { continue }
                    let reply = inside.hear(n, &out, &header, &body);
                    let _ = out.send(message_of(reply));
                    inside.tell();
                }
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    }
    house
        .inside()
        .sockets
        .retain(|socket| !socket.out.same_channel(&out));
}

fn message_of((header, body): (Value, Value)) -> Message {
    Message::text(json!([header, body]).to_string())
}

async fn answer(
    State((house, n)): State<(House, usize)>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let action = headers["soapaction"].to_str().unwrap();
    let action = action.trim_matches('"').rsplit('#').next().unwrap();
    let mut inside = house.inside();
    if !inside.speakers[n].answers() {
        return StatusCode::NOT_FOUND.into_response();
    }
    *inside.asked.entry(action.into()).or_default() += 1;
    let done = match inside.broken == Some(action) {
        true => None,
        false => inside.act(n, action, &soap::parse(&body).unwrap()),
    };
    inside.tell();
    let (status, inner) = match done {
        Some(inner) => (StatusCode::OK, inner),
        None => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "<errorCode>701</errorCode>".into(),
        ),
    };
    (status, format!("<Envelope><Body>{inner}</Body></Envelope>")).into_response()
}

impl Inside {
    fn group_id(&self, leader: usize) -> String {
        let leader = &self.speakers[leader];
        format!("{}:{}", leader.id, leader.groups)
    }

    /// Who this is about, if this speaker can answer for them.
    fn target(&self, n: usize, header: &Value) -> bool {
        let is = |name: &str, id: String| header.get(name).is_none_or(|value| *value == *id);
        let leads = self.speakers[n].leader == n;
        is("playerId", self.speakers[n].id.clone())
            && is("groupId", self.group_id(n))
            && (leads || header.get("groupId").is_none())
    }

    fn hear(
        &mut self,
        n: usize,
        out: &mpsc::UnboundedSender<Message>,
        header: &Value,
        body: &Value,
    ) -> (Value, Value) {
        let text = |name: &str| header[name].as_str().unwrap_or_default().to_string();
        let (namespace, command) = (text("namespace"), text("command"));
        *self.asked.entry(command.clone()).or_default() += 1;
        let mut success = true;
        let id = text("groupId") + &text("playerId");
        let reply = if id.is_empty() && header.get("householdId").is_none() {
            success = false;
            json!({"_objectType": "globalError", "errorCode": "ERROR_MISSING_PARAMETERS"})
        } else if !self.target(n, header) {
            success = false;
            json!({"_objectType": "groupCoordinatorChanged", "groupStatus": "GROUP_STATUS_GONE"})
        } else if command == "subscribe" {
            let mut sockets = self.sockets.iter_mut();
            let socket = sockets.find(|socket| socket.out.same_channel(out)).unwrap();
            // Whoever asks again is told again
            socket
                .subscribed
                .insert((namespace.clone(), id), Value::Null);
            json!({})
        } else if command.starts_with("get") {
            self.about(n, &namespace)
        } else {
            let volume = body["volume"].as_u64();
            let what = volume.map(|volume| format!(" {volume}"));
            let name = &self.speakers[n].name;
            self.log
                .push(format!("{name}: {command}{}", what.unwrap_or_default()));
            let all = namespace == "groupVolume";
            for (other, speaker) in self.speakers.iter_mut().enumerate() {
                if let Some(volume) = volume
                    && (other == n || (all && speaker.leader == n))
                {
                    speaker.volume = volume as u8;
                }
            }
            let me = &mut self.speakers[n];
            match command.as_str() {
                "play" => me.state = "PLAYING",
                "pause" => me.state = "PAUSED",
                "skipToNextTrack" => me.track += 1,
                "skipToPreviousTrack" => me.track -= 1,
                "setMute" => me.muted = body["muted"] == true,
                "setVolume" | "seek" => {}
                other => panic!("no speaker does {other}"),
            }
            json!({})
        };
        let header = json!({
            "namespace": namespace, "householdId": "home", "success": success,
            "cmdId": header["cmdId"],
        });
        (header, reply)
    }

    /// Sends everyone what changed of all they subscribed to.
    fn tell(&mut self) {
        let mut sockets = std::mem::take(&mut self.sockets);
        // One that sleeps doesn't hang up, and carries on afterwards as if nothing had happened
        let awake = |socket: &&mut Socket| self.speakers[socket.speaker].answers();
        for socket in sockets.iter_mut().filter(awake) {
            for ((namespace, id), said) in &mut socket.subscribed {
                let mut header = json!({"namespace": namespace, "householdId": "home"});
                let of = if id.contains(':') {
                    "groupId"
                } else {
                    "playerId"
                };
                if !id.is_empty() {
                    header[of] = id.as_str().into();
                }
                let body = if self.target(socket.speaker, &header) {
                    self.about(socket.speaker, namespace)
                } else {
                    json!({"_objectType": "groupCoordinatorChanged", "groupStatus": "GROUP_STATUS_GONE"})
                };
                if *said == body {
                    continue;
                }
                *said = body.clone();
                header["name"] = body["_objectType"].clone();
                let _ = socket.out.send(message_of((header, body)));
            }
        }
        self.sockets = sockets;
    }

    fn about(&self, n: usize, namespace: &str) -> Value {
        let me = &self.speakers[n];
        let entry = me.queue.get(me.track.wrapping_sub(1)).filter(|_| !me.tv);
        match namespace {
            "groups" => self.topology(n),
            "playerVolume" | "groupVolume" => {
                json!({"_objectType": namespace, "volume": me.volume, "muted": me.muted})
            }
            // Asked of any other, the test should fail
            "hardwareStatus" if me.model.starts_with("Move") => json!({
                "_objectType": "battery",
                "batteryPercentage": f64::from(me.battery.0),
                "chargingState": if me.battery.1 { "CHARGING" } else { "NOT_CHARGING" },
            }),
            "playback" => json!({
                "_objectType": "playbackStatus",
                "playbackState": format!("PLAYBACK_STATE_{}", me.state),
                "queueVersion": (!me.tv).then(|| me.version.to_string()),
                "itemId": entry.map(|_| me.track.to_string()),
                "positionMillis": 0,
                "availablePlaybackActions": {
                    "_objectType": "playbackAction", "canPlay": true, "canSeek": !me.tv,
                },
            }),
            "playbackMetadata" if me.tv => json!({"_objectType": "metadataStatus", "container": {
                "_objectType": "container", "name": "TV Audio", "type": "linein.homeTheater.hdmi",
            }}),
            "playbackMetadata" => json!({"_objectType": "metadataStatus"}),
            other => panic!("there's no namespace {other}"),
        }
    }

    /// As this speaker knows it.
    fn topology(&self, me: usize) -> Value {
        let known = |n: usize| n == me || !self.speakers[me].confused;
        let awake = |n: &usize| !self.speakers[*n].asleep && known(*n);
        let all = || (0..self.speakers.len()).filter(awake);
        let leaders = all().filter(|n| self.speakers[*n].leader == *n);
        let group = |n: usize| {
            let members = all().filter(|other| self.speakers[*other].leader == n);
            json!({
                "_objectType": "group", "id": self.group_id(n), "name": "",
                "coordinatorId": self.speakers[n].id,
                "playerIds": Vec::from_iter(members.map(|other| self.speakers[other].id.clone())),
            })
        };
        let player = |n: usize| {
            let Fake {
                id,
                name,
                model,
                address,
                ..
            } = &self.speakers[n];
            let url = format!("ws://{}/websocket/api", address.unwrap());
            json!({
                "_objectType": "player", "id": id, "name": name, "websocketUrl": url,
                "devices": [{
                    "_objectType": "deviceInfo", "id": id, "modelDisplayName": model,
                    "serialNumber": format!("00-00-00-00-00-0{n}:0"),
                    "websocketUrl": url,
                }],
            })
        };
        json!({
            "_objectType": "groups", "partial": false,
            "groups": Vec::from_iter(leaders.map(group)),
            "players": Vec::from_iter(all().map(player)),
        })
    }

    /// What SOAP does. None if the speaker refuses.
    fn act(&mut self, n: usize, action: &str, args: &HashMap<String, String>) -> Option<String> {
        let arg = |name| args.get(name).map_or("", String::as_str);
        let number = |name| arg(name).parse::<usize>().unwrap_or_default();
        if !["Browse", "GetZoneGroupState"].contains(&action) {
            let mut what = ["CurrentURI", "Target", "NumberOfURIs"].iter();
            let what = what.find_map(|name| args.get(*name));
            let what = what.map(|what| format!(" {what}")).unwrap_or_default();
            let name = &self.speakers[n].name;
            self.log.push(format!("{name}: {action}{what}"));
        }
        let everyone = self.speakers.clone();
        let me = &mut self.speakers[n];
        match action {
            "BecomeCoordinatorOfStandaloneGroup" => {
                let mut others = 0..everyone.len();
                let heir = others.find(|other| *other != n && everyone[*other].leader == n);
                me.leader = n;
                me.groups += 1;
                if let Some(heir) = heir {
                    me.state = "IDLE";
                    for (other, speaker) in self.speakers.iter_mut().enumerate() {
                        if speaker.leader == n && other != n {
                            speaker.leader = heir;
                        }
                    }
                    let heir = &mut self.speakers[heir];
                    (heir.queue, heir.track) = (everyone[n].queue.clone(), everyone[n].track);
                    (heir.state, heir.groups) = (everyone[n].state, heir.groups + 1);
                }
            }
            "SetAVTransportURI" if arg("CurrentURI").starts_with("x-rincon:") => {
                let id = arg("CurrentURI").trim_start_matches("x-rincon:");
                me.leader = everyone.iter().position(|other| other.id == id)?;
                me.groups += 1;
            }
            "SetAVTransportURI" => (me.tv, me.track) = (false, me.track.max(1)),
            "RemoveAllTracksFromQueue" => {
                me.queue.clear();
                me.version += 1;
                (me.track, me.state) = (0, "IDLE");
            }
            "AddMultipleURIsToQueue" => {
                let about = arg("EnqueuedURIsMetaData").split_inclusive("</DIDL-Lite>");
                let new = arg("EnqueuedURIs").split(' ').zip(about.map(str::trim));
                let new = new.map(|(uri, about)| (uri.to_string(), about.to_string()));
                let new = Vec::from_iter(new);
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
            "SetPlayMode" => {}
            "Play" => me.state = "PLAYING",
            "Stop" => me.state = "IDLE",
            "Seek" if (1..=me.queue.len()).contains(&number("Target")) => {
                me.track = number("Target");
            }
            "Browse" => {
                let page = me.queue.iter().skip(number("StartingIndex"));
                let items = page.take(number("RequestedCount")).map(|(_, about)| {
                    let start = about.find("<item").unwrap();
                    &about[start..about.rfind("</DIDL-Lite>").unwrap()]
                });
                let about = "<DIDL-Lite xmlns:dc=\"dc\" xmlns:upnp=\"upnp\">";
                let result = format!("{about}{}</DIDL-Lite>", String::from_iter(items));
                return Some(format!(
                    "<Result>{}</Result><UpdateID>{}</UpdateID><TotalMatches>{}</TotalMatches>",
                    soap::escape(&result),
                    me.version,
                    me.queue.len()
                ));
            }
            "GetZoneGroupState" => {
                let left = everyone.iter().enumerate();
                let left = left.filter(|(_, speaker)| speaker.asleep);
                let left = left.map(|(n, speaker)| {
                    let portable = speaker.model.starts_with("Move");
                    format!(
                        "<Device UUID=\"{}\" ZoneName=\"{}\" Reason=\"{}\" Mac=\"00:00:00:00:00:0{n}\" \
                         LastKnownIP=\"{}\" MoreInfo=\"BattPct:{},BattChg:NOT_CHARGING\"/>",
                        speaker.id,
                        speaker.name,
                        if portable { "sleeping" } else { "powered off" },
                        speaker.address.unwrap(),
                        speaker.battery.0,
                    )
                });
                let left = String::from_iter(left);
                let state = format!(
                    "<ZoneGroupState><VanishedDevices>{left}</VanishedDevices></ZoneGroupState>"
                );
                return Some(format!(
                    "<ZoneGroupState>{}</ZoneGroupState>",
                    soap::escape(&state)
                ));
            }
            _ => return None,
        }
        Some(String::new())
    }
}
