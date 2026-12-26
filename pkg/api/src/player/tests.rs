use super::live::State;
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::{Instant, sleep};

const KIND: &str = "fake";

fn player(name: &str) -> Player {
    Player {
        id: PlayerId::new(KIND, name),
        name: name.into(),
        icon: PlayerIcon::Speaker,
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
        can: Vec::new(),
    }
}

#[test]
fn says_only_what_changed() {
    let mut state = State::new();
    let mut seen = Seen::default();
    state.apply(KIND, Event::Players(vec![player("b"), player("A")]));
    let first = state.changes(&mut seen);
    let names = first.list.unwrap().into_iter().map(|live| live.player.name);
    assert_eq!(Vec::from_iter(names), ["A", "b"]);
    assert!(state.changes(&mut seen).is_empty());

    assert!(state.apply(KIND, volume("A", 5)));
    assert!(!state.apply(KIND, volume("A", 5)));
    assert!(!state.apply(KIND, volume("nobody", 5)));
    let next = state.changes(&mut seen);
    assert!(next.list.is_none() && next.queues.is_empty());
    assert_eq!(next.players[0].player.name, "A");

    let queue = Event::Queue(player("A").id, vec![QueueEntry::default()]);
    assert!(state.apply(KIND, queue.clone()));
    assert!(!state.apply(KIND, queue));
    let next = state.changes(&mut seen);
    assert!(next.players.is_empty());
    assert_eq!(next.queues, [player("A").id]);

    // Another kind of player has nothing to do with it
    state.apply("other", Event::Players(Vec::new()));
    assert!(state.changes(&mut seen).is_empty());
    // One that left and came back isn't what it was
    state.apply(KIND, Event::Players(vec![player("b")]));
    state.apply(KIND, Event::Players(vec![player("b"), player("A")]));
    let next = state.changes(&mut seen);
    assert_eq!(next.list.unwrap()[0].volume, None);
    assert_eq!(next.queues, [player("A").id]);
}

#[test]
fn versions_wrap_around() {
    let mut state = State::new();
    state.apply(KIND, Event::Players(vec![player("A")]));
    let mut seen = Seen::default();
    state.changes(&mut seen);
    // More than there are numbers. Everybody hears of each, also across the end
    for n in 0..70_000_u32 {
        state.apply(KIND, volume("A", (n % 2) as u8));
        assert_eq!(state.changes(&mut seen).players.len(), 1, "{n}");
    }
}

#[tokio::test(start_paused = true)]
async fn time_goes_by_without_news() {
    let mut state = State::new();
    state.apply(KIND, Event::Players(vec![player("A")]));
    assert!(state.apply(KIND, Event::Status(player("A").id, status(10_000))));
    sleep(Duration::from_secs(5)).await;
    let now = state.list(None)[0].status().unwrap();
    assert_eq!(now.position_ms, Some(15_000));
    // Where anybody would expect it
    assert!(!state.apply(KIND, Event::Status(player("A").id, status(14_000))));
    // Somebody skipped ahead
    assert!(state.apply(KIND, Event::Status(player("A").id, status(60_000))));
}

/// Fails every time, unless told otherwise.
#[derive(Default)]
struct Flaky {
    runs: Arc<AtomicUsize>,
    works: bool,
    stubborn: bool,
}

#[async_trait]
impl MediaPlayer for Flaky {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn name(&self) -> &'static str {
        "Flaky"
    }

    async fn monitor(&self, events: mpsc::Sender<Event>, stop: CancellationToken) -> Result<()> {
        let run = self.runs.fetch_add(1, Ordering::SeqCst);
        if run == 0 || self.works {
            events
                .send(Event::Players(vec![player("A")]))
                .await
                .unwrap();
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
}

struct Running {
    players: Arc<Players>,
    runs: Arc<AtomicUsize>,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

const GRACE: Duration = Duration::from_secs(8);

fn run(player: Flaky) -> Running {
    let runs = player.runs.clone();
    let players = Arc::new(Players::new(vec![Box::new(player)]));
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
