use super::fake::House;
use super::*;
use crate::app::App;
use crate::context::Ctx;
use crate::player::{
    ActionKind, Battery, NowPlaying, Player, PlayerIcon, QueueState, Source, TransportState,
    Volume, WatchCursor,
};
use crate::service;
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// A server that follows these speakers, whose commands go through `of`.
struct Server {
    app: Arc<App>,
    _dir: tempfile::TempDir,
}

async fn server(house: &House) -> Server {
    let (app, _dir) = App::test_with(house).await;
    house.log();
    Server { app, _dir }
}

impl Server {
    fn sonos(&self) -> &dyn PlayerProtocol {
        self.app.players.of(&id(0)).unwrap()
    }

    /// Waits until this is so.
    async fn until(&self, what: impl Fn(&[Player]) -> bool) -> Vec<Player> {
        let mut cursor = WatchCursor::default();
        let wait = async {
            loop {
                self.app.players.changes(&mut cursor).await;
                let mut all = self.app.players.list();
                all.sort_by_key(|player| player.id.to_string());
                if what(&all) {
                    return all;
                }
            }
        };
        let found = timeout(Duration::from_secs(10), wait).await;
        found.unwrap_or_else(|_| panic!("{:#?}", self.app.players.list()))
    }

    async fn until_queue(&self, expected: Vec<usize>) {
        self.until(|_| {
            let queue = self.app.players.queue(&id(0)).unwrap();
            let number = |entry: &QueueEntry| {
                let title = entry.title.as_ref().unwrap();
                title.split('.').next().unwrap().parse::<usize>().unwrap()
            };
            queue
                .entries
                .iter()
                .map(number)
                .eq(expected.iter().copied())
        })
        .await;
    }
}

fn id(n: usize) -> PlayerId {
    PlayerId::new(PROTOCOL_ID, &format!("RINCON_{n}"))
}

fn items(count: usize) -> Vec<QueueItem> {
    let item = |n| QueueItem {
        path: format!("/{n}.m4a"),
        mime: "audio/mp4",
        title: format!("{n}. \"Weia!\" & <Waga>"),
        artist: "Böhm’s".into(),
        album: "Rheingold".into(),
        duration_ms: Some(3_723_000),
    };
    (0..count).map(item).collect()
}

#[tokio::test]
async fn plays_from_anywhere_in_a_long_queue() {
    let house = House::new(&["Den"]).await;
    let server = server(&house).await;
    let sonos = server.sonos();
    sonos.play(&id(0), &items(120), 20).await.unwrap();
    let log = house.log();
    let start = [
        "Den: RemoveAllTracksFromQueue",
        "Den: AddMultipleURIsToQueue 16",
        "Den: AddMultipleURIsToQueue 16",
        "Den: SetAVTransportURI x-rincon-queue:RINCON_0#0",
        "Den: SetPlayMode",
        "Den: Seek 21",
        "Den: Play",
        "Den: AddMultipleURIsToQueue 16",
    ];
    assert_eq!(log[..8], start);
    server.until_queue(Vec::from_iter(0..120)).await;

    let all = server
        .until(|all| all[0].now().is_some_and(|s| s.index == Some(20)))
        .await;
    let now = all[0].now().unwrap();
    assert_eq!(now.transport, TransportState::Playing);
    assert_eq!((now.source, now.index), (Source::Queue, Some(20)));
    let current = now.current.clone().unwrap();
    assert_eq!(current.url, "http://127.0.0.1:8080/20.m4a");
    assert_eq!(current.title.unwrap(), "20. \"Weia!\" & <Waga>");
    assert_eq!(current.artist.unwrap(), "Böhm’s");
    assert_eq!(current.duration_ms, Some(3_723_000));
    assert!(now.can.contains(&ActionKind::Seek));
    assert!(!now.can.contains(&ActionKind::Previous));
}

#[tokio::test]
async fn adds_next_and_last() {
    let house = House::new(&["Den"]).await;
    let server = server(&house).await;
    let sonos = server.sonos();
    // There's nothing yet, so it plays
    sonos.enqueue(&id(0), &items(3), Place::Last).await.unwrap();
    assert!(house.log().contains(&"Den: Play".into()));
    let jump = Action::Jump { index: 1 };
    sonos.control(&id(0), jump).await.unwrap();
    house.log();
    let more: Vec<_> = items(60).split_off(10);
    sonos.enqueue(&id(0), &more, Place::Next).await.unwrap();
    let expected = [0, 1].into_iter().chain(10..60).chain([2]);
    server.until_queue(expected.collect()).await;
    sonos.enqueue(&id(0), &items(1), Place::Last).await.unwrap();
    let expected = [0, 1].into_iter().chain(10..60).chain([2, 0]);
    server.until_queue(expected.collect()).await;
    assert!(!house.log().contains(&"Den: Play".into()));

    house.change(0, |den| den.tv = true);
    let is_tv = |now: &NowPlaying| (now.source, now.index) == (Source::Tv, None);
    server.until(|all| all[0].now().is_some_and(is_tv)).await;
    let refused = sonos.enqueue(&id(0), &items(1), Place::Next).await;
    assert!(matches!(refused, Err(Error::PlayerHasNoQueue)));
}

#[tokio::test]
async fn half_a_queue_doesnt_play() {
    let house = House::new(&["Den"]).await;
    let server = server(&house).await;
    let sonos = server.sonos();
    house.inside().broken = Some("AddMultipleURIsToQueue");
    let refused = sonos.play(&id(0), &items(3), 0).await;
    assert!(matches!(refused, Err(Error::PlayerRefused)));
    assert!(!house.log().contains(&"Den: Play".into()));
}

#[tokio::test]
async fn groups_have_one_leader() {
    let house = House::new(&["Den", "Porch", "Attic"]).await;
    let server = server(&house).await;
    let sonos = server.sonos();
    let groups = async |expected: [Option<PlayerId>; 3]| {
        let is = |all: &[Player]| {
            let leaders = all.iter().map(|player| player.leader_id().cloned());
            leaders.eq(expected.clone())
        };
        server.until(is).await
    };
    groups([None, None, None]).await;
    sonos.play(&id(0), &items(2), 0).await.unwrap();
    sonos.join(&id(1), &id(0)).await.unwrap();
    sonos.join(&id(2), &id(0)).await.unwrap();
    let all = groups([None, Some(id(0)), Some(id(0))]).await;
    assert!(all[1].now().is_none());
    let refused = server.app.players.queue(&id(1));
    assert!(matches!(refused, Err(Error::NotLeader)));
    house.log();

    // Nothing is passed on to the leader, or to a member's own queue
    let to_member = [
        sonos.play(&id(1), &items(1), 0).await,
        sonos.enqueue(&id(1), &items(1), Place::Last).await,
        sonos.control(&id(1), Action::Pause).await,
        sonos.set_group_volume(&id(1), 5).await,
        sonos.join(&id(0), &id(1)).await,
    ];
    let all_refused = to_member
        .iter()
        .all(|result| matches!(result, Err(Error::NotLeader)));
    assert!(all_refused);
    assert_eq!(house.log(), [""; 0]);

    sonos.set_group_volume(&id(0), 5).await.unwrap();
    sonos.set_volume(&id(1), 7).await.unwrap();
    assert_eq!(house.log(), ["Den: setVolume 5", "Porch: setVolume 7"]);
    let is = |all: &[Player]| {
        let levels = all.iter().map(|player| player.volume().unwrap().level);
        levels.eq([5, 7, 5])
    };
    server.until(is).await;
    // It's there already
    sonos.join(&id(1), &id(0)).await.unwrap();
    assert_eq!(house.log(), [""; 0]);

    // Without its leader, the music goes on in the other rooms
    sonos.leave(&id(0)).await.unwrap();
    groups([None, None, Some(id(1))]).await;
    let plays = |now: &NowPlaying| now.transport == TransportState::Playing;
    server.until(|all| all[1].now().is_some_and(plays)).await;
}

#[tokio::test]
async fn sees_what_others_do_without_asking() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    server.sonos().play(&id(0), &items(150), 0).await.unwrap();
    server.until_queue(Vec::from_iter(0..150)).await;
    sleep(Duration::from_millis(500)).await;
    house.inside().asked.clear();
    house.change(1, |porch| (porch.volume, porch.muted) = (3, true));
    let quiet = Some(Volume {
        level: 3,
        muted: true,
    });
    server.until(|all| all[1].volume() == quiet).await;
    house.change(0, |den| den.state = "PAUSED");
    let paused = |now: &NowPlaying| now.transport == TransportState::Paused;
    server.until(|all| all[0].now().is_some_and(paused)).await;
    sleep(Duration::from_secs(1)).await;
    assert!(house.inside().asked.is_empty());

    // Only a queue has to be read, and only once, however often it changed
    for _ in 0..5 {
        house.change(0, |den| {
            den.queue.pop();
            den.version += 1;
        });
    }
    server.until_queue(Vec::from_iter(0..145)).await;
    assert_eq!(house.inside().asked, [("Browse".to_string(), 2)].into());
}

#[tokio::test]
async fn a_queue_that_cant_be_read_is_tried_again() {
    let house = House::new(&["Den"]).await;
    let server = server(&house).await;
    server.sonos().play(&id(0), &items(3), 0).await.unwrap();
    server.until_queue(vec![0, 1, 2]).await;
    house.inside().broken = Some("Browse");
    house.inside().asked.clear();
    house.change(0, |den| {
        den.queue.pop();
        den.version += 1;
    });
    let is = |state| {
        let players = &server.app.players;
        move |_: &[Player]| players.queue(&id(0)).unwrap().state == state
    };
    server.until(is(QueueState::Unreadable)).await;
    // What we had is better than nothing
    server.until_queue(vec![0, 1, 2]).await;
    // Not at once, whatever else it says
    house.change(0, |den| den.state = "PAUSED");
    sleep(Duration::from_millis(500)).await;
    assert_eq!(house.inside().asked["Browse"], 1);
    house.inside().broken = None;
    server.until_queue(vec![0, 1]).await;
    server.until(is(QueueState::Known)).await;
}

#[tokio::test]
async fn jumps_without_choosing_the_queue_again() {
    let house = House::new(&["Den"]).await;
    let server = server(&house).await;
    server.sonos().play(&id(0), &items(3), 0).await.unwrap();
    server.until_queue(vec![0, 1, 2]).await;
    house.log();
    let jump = Action::Jump { index: 2 };
    server.sonos().control(&id(0), jump).await.unwrap();
    assert_eq!(house.log(), ["Den: Seek 3", "Den: Play"]);
    house.change(0, |den| den.tv = true);
    server.sonos().control(&id(0), jump).await.unwrap();
    let queue = "Den: SetAVTransportURI x-rincon-queue:RINCON_0#0";
    assert_eq!(house.log(), [queue, "Den: Seek 3", "Den: Play"]);
}

#[tokio::test]
async fn a_new_group_member_doesnt_make_us_read_the_queue() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    server.sonos().play(&id(0), &items(3), 0).await.unwrap();
    server.until_queue(vec![0, 1, 2]).await;
    // The other one reads its own once
    let read = |_: &[Player]| {
        let queue = server.app.players.queue(&id(1));
        queue.is_ok_and(|queue| queue.state == QueueState::Known)
    };
    server.until(read).await;
    house.inside().asked.clear();
    house.change(0, |den| den.groups += 1);
    house.change(1, |porch| porch.leader = 0);
    server.until(|all| all[1].leader_id() == Some(&id(0))).await;
    sleep(Duration::from_secs(1)).await;
    assert!(!house.inside().asked.contains_key("Browse"));
    server.until_queue(vec![0, 1, 2]).await;
}

#[tokio::test]
async fn a_sleeping_speaker_leaves_and_comes_back() {
    let house = House::new(&["Den", "Move"]).await;
    let server = server(&house).await;
    house.change(1, |speaker| speaker.asleep = true);
    let left = server.until(|all| all.len() == 1).await;
    assert_eq!(left[0].name, "Den");
    house.change(1, |speaker| speaker.asleep = false);
    server.until(|all| all.len() == 2).await;
    // It follows it again
    let volume = async {
        loop {
            house.change(1, |speaker| speaker.volume += 1);
            let now = house.inside().speakers[1].volume;
            sleep(Duration::from_millis(100)).await;
            if server.app.players.list()[1].volume().map(|v| v.level) == Some(now) {
                break;
            }
        }
    };
    timeout(Duration::from_secs(10), volume).await.unwrap();
}

#[tokio::test]
async fn a_portable_speaker_sleeps_and_wakes_up() {
    let house = House::new(&["Den", "Porch"]).await;
    let asleep = |deaf| {
        house.change(1, |porch| {
            (porch.model, porch.battery) = ("Move", (43, false));
            (porch.asleep, porch.deaf) = (true, deaf);
        });
    };
    // It was asleep before we came
    asleep(2);
    let server = server(&house).await;
    let players = &server.app.players;
    let porch = players.list().remove(1);
    assert!(porch.requires_wake && porch.playback_state.is_none());
    assert_eq!((&*porch.name, porch.icon), ("Porch", PlayerIcon::Portable));
    assert_eq!(porch.battery.unwrap().percent, 43);
    assert!(matches!(players.of(&id(1)), Err(Error::PlayerAsleep)));

    players.wake(&id(1)).await.unwrap();
    assert_eq!(house.inside().speakers[1].deaf, 0);
    assert!(!players.list()[1].requires_wake);
    let says = |all: &[Player]| all[1].volume().is_some() && all[1].now().is_some();
    server.until(says).await;
    // Nothing to do
    players.wake(&id(1)).await.unwrap();

    // It doesn't hang up, so we do. Then it says everything again when it's awake, such as its volume.
    asleep(1);
    server.until(|all| all[1].requires_wake).await;
    let hung_up = async {
        let there = |house: &House| {
            house
                .inside()
                .sockets
                .iter()
                .any(|socket| socket.speaker == 1)
        };
        while there(&house) {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), hung_up).await.unwrap();
    house.change(1, |porch| porch.volume = 33);
    players.wake(&id(1)).await.unwrap();
    let louder = |all: &[Player]| all[1].volume().is_some_and(|volume| volume.level == 33);
    server.until(louder).await;
    server.until(says).await;

    // It never leaves the list
    asleep(usize::MAX);
    let is_asleep = |all: &[Player]| {
        assert_eq!(all.len(), 2);
        all[1].requires_wake
    };
    let all = server.until(is_asleep).await;
    assert!(all[1].playback_state.is_none() && !all[0].requires_wake);
    sleep(Duration::from_millis(500)).await;
    assert!(is_asleep(&players.list()));
    let nothing = players.wake(&id(1)).await;
    assert!(matches!(nothing, Err(Error::PlayerGone)));
}

#[tokio::test]
async fn connects_again_after_a_speaker_hung_up() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    server.until(|all| all[1].volume().is_some()).await;
    // One that hangs up at once would count as gone
    sleep(Duration::from_millis(200)).await;
    house.inside().sockets.retain(|socket| socket.speaker != 1);
    house.change(1, |porch| porch.volume = 33);
    let louder = |all: &[Player]| all[1].volume().is_some_and(|volume| volume.level == 33);
    server.until(louder).await;
    // A command finds the new one
    server.sonos().set_volume(&id(1), 5).await.unwrap();
    let quiet = |all: &[Player]| all[1].volume().is_some_and(|volume| volume.level == 5);
    server.until(quiet).await;
}

#[tokio::test]
async fn hears_of_the_others_while_the_first_one_sleeps() {
    let house = House::new(&["Porch", "Den"]).await;
    house.change(0, |porch| porch.model = "Move");
    let server = server(&house).await;
    house.change(0, |porch| porch.asleep = true);
    server.until(|all| all[0].requires_wake).await;
    house.change(1, |den| den.name = "Study".into());
    server.until(|all| all[1].name == "Study").await;
}

#[tokio::test]
async fn a_speaker_that_lost_its_power_is_gone() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    // It neither hangs up nor says anything, but the Den leaves it out
    house.change(1, |porch| porch.asleep = true);
    server.until(|all| all.len() == 1).await;
    // A new one is there as soon as any of the others says so
    house.change(1, |porch| porch.asleep = false);
    server.until(|all| all.len() == 2).await;
}

/// Such as after a moment without Wi-Fi. Nobody noticed, so there's no news to go by.
#[tokio::test]
async fn a_speaker_that_the_others_still_mention_is_tried_again() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    house.change(1, |porch| porch.lost = true);
    house.inside().sockets.retain(|socket| socket.speaker != 1);
    server.until(|all| all.len() == 1).await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(server.app.players.list().len(), 1);
    house.change(1, |porch| (porch.lost, porch.volume) = (false, 33));
    let is_back = |all: &[Player]| {
        let volume = all.get(1).and_then(|porch| porch.volume());
        volume.is_some_and(|volume| volume.level == 33)
    };
    server.until(is_back).await;
}

/// The others are asked whether they're there, and are.
#[tokio::test]
async fn a_speaker_that_knows_nobody_changes_nothing() {
    let house = House::new(&["Den", "Porch", "Attic"]).await;
    let server = server(&house).await;
    let sockets = |house: &House| house.inside().sockets.len();
    timeout(Duration::from_secs(5), async {
        while sockets(&house) != 3 {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    house.inside().asked.clear();
    house.change(2, |attic| attic.confused = true);
    for _ in 0..50 {
        sleep(Duration::from_millis(10)).await;
        assert_eq!(server.app.players.list().len(), 3);
        assert_eq!(sockets(&house), 3);
    }
    assert_eq!(house.inside().asked["getVolume"], 2);
}

#[tokio::test]
async fn a_portable_speaker_that_was_turned_off_is_gone() {
    let house = House::new(&["Den", "Porch"]).await;
    house.change(1, |porch| porch.model = "Move");
    let server = server(&house).await;
    house.change(1, |porch| (porch.model, porch.asleep) = ("One", true));
    server.until(|all| all.len() == 1).await;
}

#[tokio::test]
async fn icons_come_from_the_model() {
    let house = House::new(&["Den", "Porch", "Lounge", "Hall"]).await;
    let models = ["Play:5", "Move 2", "Playbar", "Amp"];
    for (speaker, model) in house.inside().speakers.iter_mut().zip(models) {
        speaker.model = model;
    }
    let server = server(&house).await;
    let all = server.until(|all| all.len() == 4).await;
    let icons: Vec<_> = all.iter().map(|player| player.icon).collect();
    use PlayerIcon::{Portable, Soundbar, Speaker};
    assert_eq!(icons, [Speaker, Portable, Soundbar, Speaker]);
}

#[tokio::test]
async fn portable_speakers_say_how_full_they_are() {
    let house = House::new(&["Den", "Porch"]).await;
    house.change(1, |porch| {
        (porch.model, porch.battery) = ("Move", (43, false))
    });
    let server = server(&house).await;
    let is = |percent, charging| {
        move |all: &[Player]| {
            all.len() == 2 && all[1].battery == Some(Battery { percent, charging })
        }
    };
    let all = server.until(is(43, false)).await;
    assert_eq!(all[0].battery, None);
    // Put on its charger
    house.change(1, |porch| porch.battery = (43, true));
    server.until(is(43, true)).await;
}

/// Turning it off has to leave nothing behind, whatever it was doing.
#[tokio::test]
async fn hangs_up_when_turned_off() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    let connected = async |expected: usize| {
        let wait = async {
            while house.inside().sockets.len() != expected {
                sleep(Duration::from_millis(10)).await;
            }
        };
        timeout(Duration::from_secs(5), wait).await.unwrap();
    };
    // One each, however much it does
    connected(2).await;
    server.sonos().play(&id(0), &items(3), 0).await.unwrap();
    server.sonos().set_volume(&id(1), 4).await.unwrap();
    connected(2).await;

    let mut ctx = Ctx::test(&server.app);
    let enabled = async |value: bool, ctx: &mut Ctx| {
        let value = serde_json::json!(value);
        let value = service::config::SetConfig { value };
        let name = "media_player.sonos.enabled".into();
        service::config::set(name, value, ctx).await.unwrap();
    };
    let sonos = server.sonos();
    let long = items(16_000);
    let den = id(0);
    let play = sonos.play(&den, &long, 0);
    let off = async {
        sleep(Duration::from_millis(100)).await;
        enabled(false, &mut ctx).await;
        connected(0).await;
    };
    let (stopped, ()) = tokio::join!(play, off);
    assert!(stopped.is_err(), "it went on filling the queue");
    house.log();
    let refused = sonos.play(&id(0), &items(1), 0).await;
    assert!(matches!(refused, Err(Error::NotFound(_))));
    assert_eq!(house.log(), [""; 0]);

    enabled(true, &mut ctx).await;
    connected(2).await;
}

#[tokio::test]
async fn speakers_get_the_name_that_we_set() {
    let house = House::new(&["Den"]).await;
    let server = server(&house).await;
    let mut ctx = Ctx::test(&server.app);
    let value = serde_json::json!("localhost");
    let host = service::config::SetConfig { value };
    service::config::set("api.host".into(), host, &mut ctx)
        .await
        .unwrap();
    let play = async {
        // It begins again with the new name
        while server.app.players.of(&id(0)).is_err()
            || server.sonos().play(&id(0), &items(1), 0).await.is_err()
        {
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(Duration::from_secs(5), play).await.unwrap();
    let address = house.inside().speakers[0].queue[0].0.clone();
    assert!(address.starts_with("http://localhost:"), "{address}");
}

#[test]
fn reads_times() {
    assert_eq!(soap::parse_time("1:02:03.000"), Some(3_723_000));
    assert_eq!(soap::parse_time("NOT_IMPLEMENTED"), None);
}
