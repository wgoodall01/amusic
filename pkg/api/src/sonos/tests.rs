use super::fake::House;
use super::*;

async fn sonos(house: &House) -> Sonos {
    let env = Env {
        listen: ([127, 0, 0, 1], 8000).into(),
        app_dir: "/".into(),
        media_dir: "/".into(),
        public_port: Some(3000),
        media_url: None,
        sonos_host: Some(house.host()),
        sonos_discovery: false,
    };
    let sonos = Sonos::new(&env).unwrap();
    sonos.discover().await.unwrap();
    house.log();
    sonos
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

async fn titles(sonos: &Sonos) -> Vec<usize> {
    let queue = sonos.queue(&id(0)).await.unwrap();
    let number = |entry: &QueueEntry| {
        let title = entry.title.as_ref().unwrap();
        title.split('.').next().unwrap().parse().unwrap()
    };
    queue.iter().map(number).collect()
}

#[tokio::test]
async fn plays_from_anywhere_in_a_long_queue() {
    let house = House::new(&["Den"]).await;
    let sonos = sonos(&house).await;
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
    assert_eq!(titles(&sonos).await, Vec::from_iter(0..120));

    let status = sonos.status(&id(0)).await.unwrap();
    assert_eq!(status.state, PlayState::Playing);
    assert_eq!((status.source, status.index), (Source::Queue, Some(20)));
    let current = status.current.unwrap();
    assert_eq!(current.url, "http://127.0.0.1:3000/20.m4a");
    assert_eq!(current.title.unwrap(), "20. \"Weia!\" & <Waga>");
    assert_eq!(current.artist.unwrap(), "Böhm’s");
    assert_eq!(current.duration_ms, Some(60_000));
    assert!(status.can.contains(&ActionKind::Seek));
    assert!(!status.can.contains(&ActionKind::Previous));
    let queue = sonos.queue(&id(0)).await.unwrap();
    assert_eq!(queue[5].duration_ms, Some(3_723_000));
}

#[tokio::test]
async fn adds_next_and_last() {
    let house = House::new(&["Den"]).await;
    let sonos = sonos(&house).await;
    // There's nothing yet, so it plays
    sonos.enqueue(&id(0), &items(3), Place::Last).await.unwrap();
    assert!(house.log().contains(&"Den: Play".into()));
    let jump = Action::Jump { index: 1 };
    sonos.control(&id(0), jump).await.unwrap();
    house.log();
    let more: Vec<_> = items(60).split_off(10);
    sonos.enqueue(&id(0), &more, Place::Next).await.unwrap();
    let expected = [0, 1].into_iter().chain(10..60).chain([2]);
    assert_eq!(titles(&sonos).await, Vec::from_iter(expected));
    sonos.enqueue(&id(0), &items(1), Place::Last).await.unwrap();
    assert_eq!(titles(&sonos).await.last(), Some(&0));
    assert!(!house.log().contains(&"Den: Play".into()));

    house.inside().speakers[0].uri = "x-sonos-htastream:x:spdif".into();
    let status = sonos.status(&id(0)).await.unwrap();
    assert_eq!((status.source, status.index), (Source::Tv, None));
    let refused = sonos.enqueue(&id(0), &items(1), Place::Next).await;
    assert!(matches!(refused, Err(Error::PlayerHasNoQueue)));
}

#[tokio::test]
async fn half_a_queue_doesnt_play() {
    let house = House::new(&["Den"]).await;
    let sonos = sonos(&house).await;
    house.inside().broken = Some("AddMultipleURIsToQueue");
    let refused = sonos.play(&id(0), &items(3), 0).await;
    assert!(matches!(refused, Err(Error::PlayerRefused)));
    assert!(!house.log().contains(&"Den: Play".into()));
}

#[tokio::test]
async fn groups_have_one_leader() {
    let house = House::new(&["Den", "Porch", "Attic"]).await;
    let sonos = sonos(&house).await;
    let groups = async || {
        let all = sonos.list().await.unwrap();
        Vec::from_iter(all.into_iter().map(|player| player.grouped_to))
    };
    assert_eq!(groups().await, [None, None, None]);
    sonos.play(&id(0), &items(2), 0).await.unwrap();
    sonos.join(&id(1), &id(0)).await.unwrap();
    sonos.join(&id(2), &id(0)).await.unwrap();
    assert_eq!(groups().await, [None, Some(id(0)), Some(id(0))]);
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
    let volumes = sonos.list().await.unwrap();
    let volumes: Vec<_> = volumes.iter().map(|player| player.volume).collect();
    assert_eq!(volumes, [Some(6), Some(7), Some(6)]);
    // They're different now
    sonos.set_group_volume(&id(0), 8).await.unwrap();
    assert_eq!(house.log()[0], "Den: SnapshotGroupVolume");

    // Without its leader, the music goes on in the other rooms
    sonos.leave(&id(0)).await.unwrap();
    assert_eq!(groups().await, [None, None, Some(id(1))]);
    let status = sonos.status(&id(1)).await.unwrap();
    assert_eq!(status.state, PlayState::Playing);
}

#[test]
fn reads_and_writes_times() {
    assert_eq!(soap::format_time(3_723_900), "1:02:03");
    assert_eq!(soap::parse_time("1:02:03.000"), Some(3_723_000));
    assert_eq!(soap::parse_time("NOT_IMPLEMENTED"), None);
}
