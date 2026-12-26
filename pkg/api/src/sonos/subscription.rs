//! Asking speakers to say when something changes, so that we needn't ask them all the time. UPnP calls
//! that GENA.

use super::soap::{Service, Subscribe};
use super::{PROTOCOL_ID, Sonos, Speaker};
use crate::error::{Error, Result};
use futures_util::future::join_all;
use rand::distr::{Alphanumeric, SampleString};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout};

/// How long a subscription lasts. If the server dies, that's also how long speakers go on calling it.
const SECONDS: u64 = 300;
const RENEW: Duration = Duration::from_secs(SECONDS / 2);
/// How long the first event may take. After that, something keeps them from us.
const FIRST_EVENT: Duration = Duration::from_secs(10);
const PATIENCE: Duration = Duration::from_secs(2);

/// Which callbacks we expect, by their token.
#[derive(Default)]
pub struct Callbacks(Mutex<HashMap<String, mpsc::Sender<Call>>>);

/// The token, and what the speaker said.
type Call = (String, String);

impl Callbacks {
    pub fn pass_on(&self, token: &str, body: String) -> Result<()> {
        let expected = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let sender = expected.get(token).ok_or(Error::NotFound("callback"))?;
        // If there are too many to keep up with, one that's lost is made up for by the next look
        let _ = sender.try_send((token.into(), body));
        Ok(())
    }

    fn expect(&self, sender: &mpsc::Sender<Call>) -> String {
        let token = Alphanumeric.sample_string(&mut rand::rng(), 32);
        let mut expected = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        expected.insert(token.clone(), sender.clone());
        token
    }

    fn forget(&self, token: &str) {
        let mut expected = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        expected.remove(token);
    }
}

/// Everything that one run of the monitor subscribed to.
pub struct Subscriptions<'a> {
    sonos: &'a Sonos,
    all: Vec<Subscription>,
    sender: mpsc::Sender<Call>,
    calls: mpsc::Receiver<Call>,
    /// Whether a speaker refused, or didn't answer.
    incomplete: bool,
    warned: bool,
}

struct Subscription {
    about: About,
    token: String,
    /// The speaker's name for it.
    id: String,
    since: Instant,
    renewed: Instant,
    /// Whether there's been an event, so that we know that they reach us.
    works: bool,
}

/// If any of it changes, it takes another subscription.
#[derive(Clone, PartialEq, Eq, Hash)]
struct About {
    speaker: String,
    address: SocketAddr,
    service: Service,
    /// Our own address, as the speaker knows it.
    server: String,
}

impl<'a> Subscriptions<'a> {
    pub fn new(sonos: &'a Sonos) -> Self {
        let (sender, calls) = mpsc::channel(256);
        Self {
            sonos,
            all: Vec::new(),
            sender,
            calls,
            incomplete: false,
            warned: false,
        }
    }

    /// Waits for an event. Says which speaker it's from, and what about.
    pub async fn next(&mut self) -> (String, Service, String) {
        loop {
            let call = self.calls.recv().await;
            let (token, body) = call.expect("there's a sender in self");
            let known = self.all.iter_mut().find(|one| one.token == token);
            if let Some(subscription) = known {
                subscription.works = true;
                let About {
                    speaker, service, ..
                } = &subscription.about;
                return (speaker.clone(), *service, body);
            }
        }
    }

    /// Whether we hear of everything that happens.
    pub fn work(&self) -> bool {
        !self.all.is_empty() && !self.incomplete && self.all.iter().all(|one| one.works)
    }

    /// Subscribes to all there is to know of these speakers, which should be awake, and to nothing else.
    pub async fn update(&mut self, speakers: &[&Speaker]) {
        let wanted = self.wanted(speakers).await;
        let (keep, drop): (Vec<_>, _) = std::mem::take(&mut self.all)
            .into_iter()
            .partition(|one| wanted.contains(&one.about));
        self.end(drop).await;

        let renewed = keep.into_iter().map(async |mut one| {
            if one.renewed.elapsed() < RENEW {
                return Some(one);
            }
            let id = Subscribe::Renew(&one.id);
            // It may have restarted, or given up on us
            if self.ask(&one.about, id).await.is_err() {
                self.sonos.callbacks.forget(&one.token);
                return None;
            }
            one.renewed = Instant::now();
            Some(one)
        });
        let mut all: Vec<_> = join_all(renewed).await.into_iter().flatten().collect();
        let known: HashSet<_> = all.iter().map(|one| one.about.clone()).collect();
        let new = wanted
            .difference(&known)
            .map(|about| self.begin(about.clone()));
        all.extend(join_all(new).await.into_iter().flatten());
        self.incomplete = all.len() < wanted.len();
        self.all = all;

        let late = |one: &Subscription| !one.works && one.since.elapsed() > FIRST_EVENT;
        if !self.warned && self.all.iter().any(late) {
            self.warned = true;
            tracing::warn!(
                "Sonos speakers can't reach this server to say what they do, so it asks them every \
                 few seconds. They get their music from the same address, so that may not work either"
            );
        }
    }

    async fn wanted(&self, speakers: &[&Speaker]) -> HashSet<About> {
        let mut wanted = HashSet::new();
        for (n, speaker) in speakers.iter().enumerate() {
            let Ok(server) = self.sonos.server_url(speaker.address).await else {
                continue;
            };
            let mut services = vec![Service::RenderingControl];
            if speaker.is_leader() {
                services.extend([
                    Service::AvTransport,
                    Service::GroupRenderingControl,
                    Service::ContentDirectory,
                ]);
            }
            if n == 0 {
                // Each would say the same
                services.push(Service::ZoneGroupTopology);
            }
            wanted.extend(services.into_iter().map(|service| About {
                speaker: speaker.id.clone(),
                address: speaker.address,
                service,
                server: server.clone(),
            }));
        }
        wanted
    }

    async fn begin(&self, about: About) -> Option<Subscription> {
        // Before asking, because the first event can overtake the answer
        let token = self.sonos.callbacks.expect(&self.sender);
        let url = format!(
            "{}/api/v1/players/callback/{PROTOCOL_ID}/{token}",
            about.server
        );
        match self.ask(&about, Subscribe::To(&url)).await {
            Ok(id) => Some(Subscription {
                about,
                token,
                id,
                since: Instant::now(),
                renewed: Instant::now(),
                works: false,
            }),
            Err(error) => {
                tracing::debug!(speaker = about.speaker, %error, "can't subscribe");
                self.sonos.callbacks.forget(&token);
                None
            }
        }
    }

    async fn ask(&self, about: &About, what: Subscribe<'_>) -> Result<String> {
        let client = &self.sonos.client;
        let answer = client.subscribe(about.address, about.service, what, SECONDS);
        timeout(PATIENCE, answer)
            .await
            .unwrap_or(Err(Error::PlayerGone))
    }

    async fn end(&self, subscriptions: Vec<Subscription>) {
        let all = subscriptions.iter().map(async |one| {
            self.sonos.callbacks.forget(&one.token);
            let About {
                address, service, ..
            } = one.about;
            let done = self.sonos.client.unsubscribe(address, service, &one.id);
            let _ = timeout(PATIENCE, done).await;
        });
        join_all(all).await;
    }

    pub async fn end_all(&mut self) {
        let all = std::mem::take(&mut self.all);
        self.end(all).await;
    }
}
