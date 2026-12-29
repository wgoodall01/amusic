use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::{Instant, sleep};

const PROTOCOL_ID: &str = "fake";

fn player(name: &str) -> FoundPlayer {
    FoundPlayer {
        id: id(name),
        name: name.into(),
        icon: PlayerIcon::Speaker,
        groupable: Groupable::SameProtocol,
        serial: None,
        ip: None,
        pages: Vec::new(),
        battery: None,
        requires_wake: false,
        leader_id: None,
    }
}

fn id(name: &str) -> PlayerId {
    PlayerId::new(PROTOCOL_ID, name)
}

fn volume(name: &str, level: u8) -> Event {
    let volume = Volume {
        level,
        muted: false,
    };
    Event::Volume(id(name), volume)
}

fn now(name: &str, position_ms: i64) -> Event {
    let now = NowPlaying {
        transport: TransportState::Playing,
        source: Source::Queue,
        current: None,
        index: Some(0),
        position_ms: Some(position_ms),
        heard_at: Instant::now(),
        can: Vec::new(),
    };
    Event::NowPlaying(id(name), now)
}

fn queue(name: &str, length: usize) -> Event {
    let queue = Queue {
        entries: Arc::new(vec![QueueEntry::default(); length]),
        state: QueueState::Known,
    };
    Event::Queue(id(name), queue)
}

/// A list, and somebody who's told of its changes.
#[derive(Default)]
struct Told {
    list: PlayerList,
    cursor: WatchCursor,
}

impl Told {
    /// What they're told after this: `all` the players, or `one`, and whose queue changed.
    fn after(&mut self, event: Event) -> String {
        self.after_of(PROTOCOL_ID, event)
    }

    fn after_of(&mut self, protocol_id: &str, event: Event) -> String {
        self.list.apply(protocol_id, event);
        let changes = self.cursor.diff(&self.list);
        let mut said = Vec::new();
        if let Some(all) = changes.list {
            said.push(format!(
                "all:{}",
                all.iter().map(|p| &*p.name).collect::<String>()
            ));
        }
        said.extend(changes.player.map(|player| format!("one:{}", player.name)));
        let queues = changes.queues.iter();
        said.extend(queues.map(|id| format!("queue:{}", id.of_protocol(PROTOCOL_ID).unwrap())));
        said.join(" ")
    }
}

#[test]
fn says_only_what_changed() {
    let mut told = Told::default();
    let both = || Event::Players(vec![player("b"), player("A")]);
    assert_eq!(told.after(both()), "all:Ab");
    assert_eq!(told.after(both()), "");
    assert_eq!(told.after(volume("A", 5)), "one:A");
    assert_eq!(told.after(volume("A", 5)), "");
    assert_eq!(told.after(volume("nobody", 5)), "");
    // A queue is by itself
    assert_eq!(told.after(queue("A", 1)), "queue:A");
    assert_eq!(told.after(queue("A", 1)), "");
    assert_eq!(told.after(now("A", 0)), "one:A");
    // Another protocol has nothing to do with it
    assert_eq!(told.after_of("other", Event::Players(Vec::new())), "");
    // One that left and came back isn't what it was
    assert_eq!(told.after(Event::Players(vec![player("b")])), "all:b");
    assert_eq!(told.after(both()), "all:Ab");
    assert_eq!(told.list.player(&id("A")).unwrap().volume(), None);
    assert_eq!(told.after(queue("A", 1)), "queue:A");
    // Another name can put it in another place
    let renamed = FoundPlayer {
        name: "c".into(),
        ..player("A")
    };
    assert_eq!(
        told.after(Event::Players(vec![player("b"), renamed])),
        "all:bc"
    );
    assert_eq!(told.after(Event::Players(Vec::new())), "all:");
    assert_eq!(told.after(Event::Players(Vec::new())), "");
}

#[test]
fn nobody_sees_half_of_a_group() {
    let mut told = Told::default();
    let group = |leader: Option<&str>| {
        let member = |name: &str| FoundPlayer {
            leader_id: leader.filter(|leader| *leader != name).map(id),
            ..player(name)
        };
        Event::Players(vec![member("A"), member("b")])
    };
    told.after(group(None));
    for event in [volume("b", 7), now("b", 0), queue("b", 2)] {
        assert_ne!(told.after(event), "");
    }
    // It only has its volume from before, and its queue is gone
    assert_eq!(told.after(group(Some("A"))), "one:b");
    let b = told.list.player(&id("b")).unwrap();
    let (leader, level) = (b.leader_id(), b.volume().map(|volume| volume.level));
    assert_eq!((leader, level), (Some(&id("A")), Some(7)));
    assert!(b.now().is_none());
    assert!(matches!(told.list.queue(&id("b")), Err(Error::NotLeader)));
    // What it said before that comes too late
    assert_eq!(told.after(now("b", 0)), "");
    assert_eq!(told.after(queue("b", 2)), "");
    // Another leader changes both at once
    assert_eq!(told.after(group(Some("b"))), "all:Ab");
    assert_eq!(told.list.queue(&id("b")).unwrap(), Queue::default());
}

#[tokio::test(start_paused = true)]
async fn time_goes_by_without_news() {
    let mut told = Told::default();
    told.after(Event::Players(vec![player("A")]));
    assert_eq!(told.after(now("A", 10_000)), "one:A");
    sleep(Duration::from_secs(5)).await;
    let position = told.list.list(None)[0].now().unwrap().position_now();
    assert_eq!(position, Some(15_000));
    // Where anybody would expect it
    assert_eq!(told.after(now("A", 14_000)), "");
    // Somebody skipped ahead
    assert_eq!(told.after(now("A", 60_000)), "one:A");
    // It's a little slower than we think. Nobody is ever wrong by more than the slack
    let mut news = 0;
    for second in 1..=100 {
        sleep(Duration::from_secs(1)).await;
        news += usize::from(!told.after(now("A", 60_000 + second * 950)).is_empty());
        let position = told.list.list(None)[0].now().unwrap().position_now();
        assert!((position.unwrap() - (60_000 + second * 950)).abs() <= 2_000);
    }
    assert_eq!(news, 2);
}

#[tokio::test(start_paused = true)]
async fn nothing_new_wakes_nobody() {
    let players = Players::new(Vec::new());
    let mut cursor = WatchCursor::default();
    assert_eq!(players.changes(&mut cursor).await.list, Some(Vec::new()));
    let wait = tokio::time::timeout(Duration::from_secs(1), players.changes(&mut cursor));
    assert!(wait.await.is_err());
}

/// Fails every time, unless told otherwise.
#[derive(Default)]
struct Flaky {
    runs: Arc<AtomicUsize>,
    works: bool,
    stubborn: bool,
    off: Arc<AtomicBool>,
    /// Another protocol, and its players.
    says: Option<(&'static str, Vec<FoundPlayer>)>,
}

#[async_trait]
impl PlayerProtocol for Flaky {
    fn protocol_id(&self) -> &'static str {
        self.says.as_ref().map_or(PROTOCOL_ID, |says| says.0)
    }

    fn name(&self) -> &'static str {
        "Flaky"
    }

    async fn enabled(&self) -> Result<bool> {
        Ok(!self.off.load(Ordering::SeqCst))
    }

    async fn monitor(&self, events: mpsc::Sender<Event>, stop: CancellationToken) -> Result<()> {
        let run = self.runs.fetch_add(1, Ordering::SeqCst);
        if run == 0 || self.works {
            let says = self.says.as_ref();
            let players = says.map_or_else(|| vec![player("A")], |says| says.1.clone());
            events.send(Event::Players(players)).await.unwrap();
        }
        if self.stubborn {
            std::future::pending::<()>().await;
        }
        if self.works {
            stop.cancelled().await;
            return Ok(());
        }
        assert!(run != 1, "a panic is only another failure");
        Err(Error::PlayerGone)
    }

    async fn play(&self, _: &PlayerId, _: &[QueueItem], _: usize) -> Result<()> {
        unimplemented!()
    }
    async fn enqueue(&self, _: &PlayerId, _: &[QueueItem], _: Place) -> Result<()> {
        unimplemented!()
    }
    async fn control(&self, _: &PlayerId, _: Action) -> Result<()> {
        unimplemented!()
    }
    async fn set_group_volume(&self, _: &PlayerId, _: u8) -> Result<()> {
        unimplemented!()
    }
    async fn set_volume(&self, _: &PlayerId, _: u8) -> Result<()> {
        unimplemented!()
    }
    async fn set_muted(&self, _: &PlayerId, _: bool) -> Result<()> {
        unimplemented!()
    }
    async fn join(&self, _: &PlayerId, _: &PlayerId) -> Result<()> {
        Ok(())
    }
}

struct Running {
    players: Arc<Players>,
    runs: Arc<AtomicUsize>,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

const GRACE: Duration = Duration::from_secs(8);

fn run(player: Flaky) -> Running {
    run_all(vec![player])
}

fn run_all(all: Vec<Flaky>) -> Running {
    let runs = all[0].runs.clone();
    let boxed = |player| Box::new(player) as Box<dyn PlayerProtocol>;
    let players = Arc::new(Players::new(all.into_iter().map(boxed).collect()));
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (players, shutdown) = (players.clone(), shutdown.clone());
        async move { players.run(&shutdown, GRACE).await }
    });
    Running {
        players,
        runs,
        shutdown,
        task,
    }
}

#[tokio::test(start_paused = true)]
async fn a_monitor_that_fails_begins_again() {
    let Running {
        players,
        runs,
        shutdown,
        task,
    } = run(Flaky::default());
    let mut now = 0;
    // When, how often it has run by then, and how many players there are
    let cases = [
        (500, 1, 1),
        (1_500, 2, 1),
        (10_500, 2, 1),
        (11_500, 3, 0),
        (71_500, 4, 0),
        (131_500, 5, 0),
    ];
    for (at, expected, count) in cases {
        sleep(Duration::from_millis(at - now)).await;
        now = at;
        assert_eq!(runs.load(Ordering::SeqCst), expected, "at {at}");
        assert_eq!(players.list().len(), count, "at {at}");
        let monitor = &players.monitors()[0];
        assert_eq!(monitor.state, MonitorState::Waiting);
        assert!(monitor.next_try_at.is_some());
        let error = if expected == 2 {
            "it panicked"
        } else {
            "The player doesn't answer"
        };
        assert_eq!(monitor.error.as_deref(), Some(error));
    }
    // Somebody doesn't want to wait
    players.restart();
    sleep(Duration::from_millis(10)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 6);
    shutdown.cancel();
    task.await.unwrap();
    assert_eq!(players.monitors()[0].state, MonitorState::Stopped);
}

#[tokio::test(start_paused = true)]
async fn monitors_restart_and_stop() {
    let works = Flaky {
        works: true,
        ..Flaky::default()
    };
    let Running {
        players,
        runs,
        shutdown,
        task,
    } = run(works);
    sleep(Duration::from_secs(100)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    players.restart();
    sleep(Duration::from_millis(10)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 2);
    let monitor = &players.monitors()[0];
    assert_eq!(
        (monitor.state, monitor.error.as_ref()),
        (MonitorState::Running, None)
    );
    assert_eq!(players.list().len(), 1);
    let began = Instant::now();
    shutdown.cancel();
    task.await.unwrap();
    assert!(began.elapsed() < Duration::from_secs(1));

    // One that won't stop doesn't hold up the server
    let stubborn = Flaky {
        stubborn: true,
        ..Flaky::default()
    };
    let Running { shutdown, task, .. } = run(stubborn);
    sleep(Duration::from_secs(1)).await;
    let began = Instant::now();
    shutdown.cancel();
    task.await.unwrap();
    assert_eq!(began.elapsed().as_secs(), GRACE.as_secs());
}

#[tokio::test(start_paused = true)]
async fn a_protocol_can_be_off() {
    let flaky = Flaky {
        works: true,
        ..Flaky::default()
    };
    let off = flaky.off.clone();
    off.store(true, Ordering::SeqCst);
    let Running {
        players,
        runs,
        shutdown,
        task,
    } = run(flaky);
    let switch = async |to_off: bool| {
        off.store(to_off, Ordering::SeqCst);
        players.restart();
        sleep(Duration::from_secs(1)).await;
        let state = players.monitors()[0].state;
        let reachable = players.of(&id("A")).is_ok();
        (state, players.list().len(), reachable)
    };
    sleep(Duration::from_secs(100)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    // Also if it's told what it is already
    assert_eq!(switch(true).await, (MonitorState::Off, 0, false));
    assert_eq!(switch(false).await, (MonitorState::Running, 1, true));
    assert_eq!(switch(true).await, (MonitorState::Off, 0, false));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    shutdown.cancel();
    task.await.unwrap();
    assert_eq!(players.monitors()[0].state, MonitorState::Stopped);
}

#[tokio::test(start_paused = true)]
async fn only_players_of_one_protocol_join() {
    let speaking = |protocol_id, names: [(&str, Groupable); 3]| Flaky {
        works: true,
        says: Some((
            protocol_id,
            Vec::from(names.map(|(name, groupable)| FoundPlayer {
                id: PlayerId::new(protocol_id, name),
                groupable,
                ..player(name)
            })),
        )),
        ..Flaky::default()
    };
    let names = [
        ("a_1", Groupable::SameProtocol),
        ("b", Groupable::SameProtocol),
        ("alone", Groupable::Never),
    ];
    let running = run_all(vec![speaking("one", names), speaking("two", names)]);
    sleep(Duration::from_secs(1)).await;
    let cases = [
        ("one_b", "one_a_1", "Ok(())"),
        ("one_b", "two_b", "together"),
        ("one_alone", "one_b", "can't be in a group"),
        ("one_b", "one_alone", "can't be in a group"),
        ("one_b", "one_nobody", "NotFound"),
        ("three_b", "one_b", "NotFound"),
    ];
    for (id, leader, expected) in cases {
        let (id, leader) = (id.parse().unwrap(), leader.parse().unwrap());
        let result = format!("{:?}", running.players.join(&id, &leader).await);
        assert!(result.contains(expected), "{id} to {leader}: {result}");
    }
    running.shutdown.cancel();
    running.task.await.unwrap();
}
