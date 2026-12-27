use super::live::State;
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::{Instant, sleep};

const PROTOCOL_ID: &str = "fake";

fn player(name: &str) -> Player {
    Player {
        id: PlayerId::new(PROTOCOL_ID, name),
        name: name.into(),
        icon: PlayerIcon::Speaker,
        groupable: Groupable::SameProtocol,
        serial: None,
        diagnostics_url: None,
        grouped_to: None,
    }
}

fn volume(name: &str, level: u8) -> Event {
    Event::Volume(
        player(name).id,
        Volume {
            level,
            muted: false,
        },
    )
}

fn status(position_ms: i64) -> Status {
    Status {
        state: PlayState::Playing,
        source: Source::Queue,
        current: None,
        index: Some(0),
        position_ms: Some(position_ms),
        queue: QueueState::Known,
        can: Vec::new(),
    }
}

#[test]
fn says_only_what_changed() {
    let mut state = State::new();
    let mut seen = Seen::default();
    state.apply(PROTOCOL_ID, Event::Players(vec![player("b"), player("A")]));
    let first = state.changes(&mut seen);
    let names = first.list.unwrap().into_iter().map(|live| live.player.name);
    assert_eq!(Vec::from_iter(names), ["A", "b"]);
    assert!(state.changes(&mut seen).is_empty());

    assert!(state.apply(PROTOCOL_ID, volume("A", 5)));
    assert!(!state.apply(PROTOCOL_ID, volume("A", 5)));
    assert!(!state.apply(PROTOCOL_ID, volume("nobody", 5)));
    let next = state.changes(&mut seen);
    assert!(next.list.is_none() && next.queues.is_empty());
    assert_eq!(next.players[0].player.name, "A");

    let queue = Event::Queue(player("A").id, vec![QueueEntry::default()]);
    assert!(state.apply(PROTOCOL_ID, queue.clone()));
    assert!(!state.apply(PROTOCOL_ID, queue));
    let next = state.changes(&mut seen);
    assert!(next.players.is_empty());
    assert_eq!(next.queues, [player("A").id]);

    // Another protocol has nothing to do with it
    state.apply("other", Event::Players(Vec::new()));
    assert!(state.changes(&mut seen).is_empty());
    // One that left and came back isn't what it was
    state.apply(PROTOCOL_ID, Event::Players(vec![player("b")]));
    state.apply(PROTOCOL_ID, Event::Players(vec![player("b"), player("A")]));
    let next = state.changes(&mut seen);
    assert_eq!(next.list.unwrap()[0].volume, None);
    assert_eq!(next.queues, [player("A").id]);
}

#[test]
fn versions_wrap_around() {
    let mut state = State::new();
    state.apply(PROTOCOL_ID, Event::Players(vec![player("A")]));
    let mut seen = Seen::default();
    state.changes(&mut seen);
    // More than there are numbers. Everybody hears of each, also across the end
    for n in 0..70_000_u32 {
        state.apply(PROTOCOL_ID, volume("A", (n % 2) as u8));
        assert_eq!(state.changes(&mut seen).players.len(), 1, "{n}");
    }
}

#[tokio::test(start_paused = true)]
async fn time_goes_by_without_news() {
    let mut state = State::new();
    state.apply(PROTOCOL_ID, Event::Players(vec![player("A")]));
    assert!(state.apply(PROTOCOL_ID, Event::Status(player("A").id, status(10_000))));
    sleep(Duration::from_secs(5)).await;
    let now = state.list(None)[0].status().unwrap();
    assert_eq!(now.position_ms, Some(15_000));
    // Where anybody would expect it
    assert!(!state.apply(PROTOCOL_ID, Event::Status(player("A").id, status(14_000))));
    // Somebody skipped ahead
    assert!(state.apply(PROTOCOL_ID, Event::Status(player("A").id, status(60_000))));
}

/// Fails every time, unless told otherwise.
#[derive(Default)]
struct Flaky {
    runs: Arc<AtomicUsize>,
    works: bool,
    stubborn: bool,
    off: Arc<AtomicBool>,
    /// Another protocol, and its players.
    says: Option<(&'static str, Vec<Player>)>,
}

#[async_trait]
impl MediaPlayer for Flaky {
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
    let boxed = |player| Box::new(player) as Box<dyn MediaPlayer>;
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
        let reachable = players.of(&player("A").id).is_ok();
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
            Vec::from(names.map(|(name, groupable)| Player {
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
