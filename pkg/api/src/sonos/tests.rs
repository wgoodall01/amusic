use super::fake::House;
use super::*;
use crate::app::App;
use crate::context::Ctx;
use crate::player::{Live, Seen};
use crate::service;
use tokio::time::timeout;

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
    fn sonos(&self) -> &dyn MediaPlayer {
        self.app.players.of(&id(0)).unwrap()
    }

    /// Waits until this is so.
    async fn until(&self, what: impl Fn(&[Live]) -> bool) -> Vec<Live> {
        let mut seen = Seen::default();
        let wait = async {
            loop {
                self.app.players.changes(&mut seen).await;
                let mut all = self.app.players.list();
                all.sort_by_key(|live| live.player.id.to_string());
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
            queue.iter().map(number).eq(expected.iter().copied())
        })
        .await;
    }
}

fn id(n: usize) -> PlayerId {
    PlayerId::new(KIND, &format!("RINCON_{n}"))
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

    let live = server
        .until(|all| all[0].status().is_some_and(|s| s.index == Some(20)))
        .await;
    let status = live[0].status().unwrap();
    assert_eq!(status.state, PlayState::Playing);
    assert_eq!((status.source, status.index), (Source::Queue, Some(20)));
    let current = status.current.unwrap();
    assert_eq!(current.url, "http://127.0.0.1:8080/20.m4a");
    assert_eq!(current.title.unwrap(), "20. \"Weia!\" & <Waga>");
    assert_eq!(current.artist.unwrap(), "Böhm’s");
    assert_eq!(current.duration_ms, Some(60_000));
    assert!(status.can.contains(&ActionKind::Seek));
    assert!(!status.can.contains(&ActionKind::Previous));
    let queue = server.app.players.queue(&id(0)).unwrap();
    assert_eq!(queue[5].duration_ms, Some(3_723_000));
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

    house.inside().speakers[0].uri = "x-sonos-htastream:x:spdif".into();
    let is_tv = |status: Status| (status.source, status.index) == (Source::Tv, None);
    server.until(|all| all[0].status().is_some_and(is_tv)).await;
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
        let is = |all: &[Live]| all.iter().map(|live| &live.player.grouped_to).eq(&expected);
        server.until(is).await
    };
    groups([None, None, None]).await;
    sonos.play(&id(0), &items(2), 0).await.unwrap();
    let grouping = sonos.grouping().unwrap();
    grouping.join(&id(1), &id(0)).await.unwrap();
    grouping.join(&id(2), &id(0)).await.unwrap();
    let all = groups([None, Some(id(0)), Some(id(0))]).await;
    assert!(all[1].status().is_none());
    let refused = server.app.players.queue(&id(1));
    assert!(matches!(refused, Err(Error::NotLeader)));
    house.log();

    // Nothing is passed on to the leader, or to a member's own queue
    let to_member = [
        sonos.play(&id(1), &items(1), 0).await,
        sonos.enqueue(&id(1), &items(1), Place::Last).await,
        sonos.control(&id(1), Action::Pause).await,
        sonos.set_group_volume(&id(1), 5).await,
        grouping.join(&id(0), &id(1)).await,
    ];
    let all_refused = to_member
        .iter()
        .all(|result| matches!(result, Err(Error::NotLeader)));
    assert!(all_refused);
    assert_eq!(house.log(), [""; 0]);

    // A drag of the slider remembers the differences once
    sonos.set_group_volume(&id(0), 5).await.unwrap();
    sonos.set_group_volume(&id(0), 6).await.unwrap();
    sonos.set_volume(&id(1), 7).await.unwrap();
    let expected = [
        "Den: SnapshotGroupVolume",
        "Den: SetGroupVolume 5",
        "Den: SetGroupVolume 6",
        "Porch: SetVolume 7",
    ];
    assert_eq!(house.log(), expected);
    let expected = [6, 7, 6];
    let is = |all: &[Live]| {
        all.iter()
            .map(|live| live.volume.unwrap().level)
            .eq(expected)
    };
    server.until(is).await;
    // They're different now
    sonos.set_group_volume(&id(0), 8).await.unwrap();
    assert_eq!(house.log()[0], "Den: SnapshotGroupVolume");

    // Without its leader, the music goes on in the other rooms
    grouping.leave(&id(0)).await.unwrap();
    groups([None, None, Some(id(1))]).await;
    let plays = |status: Status| status.state == PlayState::Playing;
    server.until(|all| all[1].status().is_some_and(plays)).await;
}

#[tokio::test]
async fn sees_what_others_do() {
    let house = House::new(&["Den", "Porch"]).await;
    let server = server(&house).await;
    server.sonos().play(&id(0), &items(150), 0).await.unwrap();
    server.until_queue(Vec::from_iter(0..150)).await;
    // Somebody turns it down at the speaker
    house.inside().asked.clear();
    house.inside().speakers[1].volume = 3;
    let quiet = Some(Volume {
        level: 3,
        muted: false,
    });
    server.until(|all| all[1].volume == quiet).await;
    // The queue is the same, so nobody read all of it again
    while house.inside().asked.get("Browse").is_none_or(|n| *n < 4) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let inside = house.inside();
    assert!(inside.asked["Browse"] <= inside.asked["GetPositionInfo"]);
}

#[tokio::test]
async fn a_sleeping_speaker_leaves_and_comes_back() {
    let house = House::new(&["Den", "Move"]).await;
    let server = server(&house).await;
    house.inside().speakers[1].silent = true;
    let began = Instant::now();
    let wait = Duration::from_secs(20);
    let gone = async {
        while server.app.players.list().len() == 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(wait, gone).await.unwrap();
    assert!(began.elapsed() >= Duration::from_secs(9));
    assert_eq!(server.app.players.list()[0].player.name, "Den");
    house.inside().speakers[1].silent = false;
    server.until(|all| all.len() == 2).await;
}

#[tokio::test]
async fn icons_come_from_the_model() {
    let models = ["Sonos Play:5", "Sonos Move 2", "Sonos PLAYBAR", "Sonos Amp"];
    let house = House::new(&["Den", "Porch", "Lounge", "Hall"]).await;
    for (speaker, model) in house.inside().speakers.iter_mut().zip(models) {
        speaker.model = model;
    }
    let server = server(&house).await;
    let all = server.until(|all| all.len() == 4).await;
    let icons: Vec<_> = all.iter().map(|live| live.player.icon).collect();
    use PlayerIcon::{Portable, Soundbar, Speaker};
    assert_eq!(icons, [Speaker, Portable, Soundbar, Speaker]);
}

#[tokio::test]
async fn speakers_say_what_they_do() {
    let house = House::new(&["Den", "Porch"]).await;
    let (app, _dir) = App::test_listening(&house).await;
    let server = Server { app, _dir };
    // Four each, and one about the groups
    let subscribed = async |expected: usize| {
        let wait = async {
            while house.inside().subscribers.len() != expected {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let done = timeout(Duration::from_secs(5), wait).await;
        let now = house.inside().subscribers.clone();
        assert!(done.is_ok(), "expected {expected}, not {now:#?}");
    };
    subscribed(9).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Nobody asks any more, and still we hear of it at once
    house.inside().asked.clear();
    let began = Instant::now();
    house.inside().speakers[1].volume = 3;
    house.inside().speakers[1].muted = true;
    house.tell();
    let all = server.until(|all| all[1].volume.unwrap().level == 3).await;
    assert!(!all[1].volume.unwrap().muted, "the event didn't say that");
    house.inside().speakers[0].state = "PLAYING";
    house.tell();
    let plays = |status: Status| status.state == PlayState::Playing;
    server.until(|all| all[0].status().is_some_and(plays)).await;
    assert!(began.elapsed() < Duration::from_secs(1));
    tokio::time::sleep(Duration::from_secs(3)).await;
    let asked = std::mem::take(&mut house.inside().asked);
    assert_eq!(asked.get("GetZoneGroupState"), None, "{asked:?}");
    assert_eq!(asked.get("GetVolume"), None, "{asked:?}");

    // A member has nothing of its own to say but its volume
    let grouping = server.sonos().grouping().unwrap();
    grouping.join(&id(1), &id(0)).await.unwrap();
    server
        .until(|all| all[1].player.grouped_to == Some(id(0)))
        .await;
    subscribed(6).await;
    server.sonos().play(&id(0), &items(3), 0).await.unwrap();
    server.until_queue(vec![0, 1, 2]).await;

    // Nobody else can say something for them
    let refused = server.app.players.callback(KIND, "guess", "<x/>".into());
    assert!(matches!(refused, Err(Error::NotFound(_))));
    // What's no event does no harm
    let callback = house
        .inside()
        .subscribers
        .values()
        .next()
        .unwrap()
        .2
        .clone();
    let token = callback.rsplit('/').next().unwrap();
    server
        .app
        .players
        .callback(KIND, token, "nonsense".into())
        .unwrap();

    server.app.shutdown.cancel();
    subscribed(0).await;
    assert_eq!(server.app.players.monitors()[0].error, None);
}

#[tokio::test]
async fn speakers_get_the_name_that_we_set() {
    let house = House::new(&["Den"]).await;
    let (app, _dir) = App::test_listening(&house).await;
    let server = Server { app, _dir };
    let called = async |start: &str| {
        let wait = async {
            loop {
                let subscribers = house.inside().subscribers.clone();
                let ours = subscribers.values().filter(|one| one.2.starts_with(start));
                if subscribers.len() == 5 && ours.count() == 5 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        timeout(Duration::from_secs(5), wait).await.unwrap();
    };
    called("http://127.0.0.1:").await;

    let mut ctx = Ctx::test(&server.app);
    let value = serde_json::json!("localhost");
    let host = service::config::SetConfig { value };
    service::config::set("api.host".into(), host, &mut ctx)
        .await
        .unwrap();
    called("http://localhost:").await;
    server.sonos().play(&id(0), &items(1), 0).await.unwrap();
    let address = house.inside().speakers[0].queue[0].0.clone();
    assert!(address.starts_with("http://localhost:"), "{address}");

    service::config::reset("api.host".into(), &mut ctx)
        .await
        .unwrap();
    called("http://127.0.0.1:").await;
}

#[test]
fn reads_events() {
    let change = "<Event><InstanceID val=\"0\"><Volume channel=\"Master\" val=\"5\"/>\
        <Volume channel=\"LF\" val=\"100\"/><CurrentTrackMetaData val=\"\"/></InstanceID></Event>";
    let event = format!(
        "<a><b><LastChange>{}</LastChange></b></a>",
        soap::escape(change)
    );
    let event = soap::parse_event(&event).unwrap();
    assert_eq!(event.number("Volume"), Some(5));
    assert_eq!(event.get("CurrentTrackMetaData"), None);
    assert!(event.has("CurrentTrackMetaData") && !event.has("Mute"));
}

#[test]
fn reads_and_writes_times() {
    assert_eq!(soap::format_time(3_723_900), "1:02:03");
    assert_eq!(soap::parse_time("1:02:03.000"), Some(3_723_000));
    assert_eq!(soap::parse_time("NOT_IMPLEMENTED"), None);
}
