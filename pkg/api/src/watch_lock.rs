//! A value in a lock, which tells those who watch it when somebody has changed it.
//!
//! Inside, parts of the value can be `Versioned`, so that a watcher finds out which of them changed. There's
//! only one lock, so whoever reads sees all of a change or nothing of it.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::sync::watch;

/// Everything counts on from here. With a count each, something that left and came back could seem never
/// to have changed. It begins close to the end, so that every server goes past that soon, and not only one
/// that's been up for months.
static LAST: AtomicU32 = AtomicU32::new(u32::MAX - 500);

fn next_version() -> u32 {
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// A value whose version is another one after each change. Versions wrap around, so the only question to
/// ask of two is whether they're the same.
///
/// A version covers all that's inside, also another `Versioned`: the only way to that is through `write`.
/// What should change without this one goes next to it, and not into it.
#[derive(Debug, Clone)]
pub struct Versioned<T> {
    value: T,
    version: u32,
}

impl<T> Versioned<T> {
    pub fn new(value: T) -> Self {
        let version = next_version();
        Self { value, version }
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// Only gives it a new version if it isn't the same already.
    pub fn set(&mut self, value: T)
    where
        T: PartialEq,
    {
        if self.value != value {
            *self.write() = value;
        }
    }

    /// Gives it a new version once the guard is dropped, if that was used to change it.
    pub fn write(&mut self) -> VersionGuard<'_, T> {
        VersionGuard {
            versioned: self,
            changed: false,
        }
    }
}

impl<T> Deref for Versioned<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

pub struct VersionGuard<'a, T> {
    versioned: &'a mut Versioned<T>,
    changed: bool,
}

impl<T> Deref for VersionGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.versioned.value
    }
}

impl<T> DerefMut for VersionGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.changed = true;
        &mut self.versioned.value
    }
}

impl<T> Drop for VersionGuard<'_, T> {
    fn drop(&mut self) {
        if self.changed {
            self.versioned.version = next_version();
        }
    }
}

/// It's locked with `std`, whose guards the compiler doesn't let a task keep while it waits for something.
pub struct WatchLock<T> {
    value: RwLock<T>,
    bell: watch::Sender<()>,
}

impl<T> WatchLock<T> {
    pub fn new(value: T) -> Self {
        Self {
            value: RwLock::new(value),
            bell: watch::Sender::new(()),
        }
    }

    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        self.value.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wakes the watchers once the guard is dropped, if that was used to change something.
    pub fn write(&self) -> WriteGuard<'_, T> {
        let value = self.value.write().unwrap_or_else(PoisonError::into_inner);
        WriteGuard {
            value: Some(value),
            bell: &self.bell,
            changed: false,
        }
    }

    pub fn watch(&self) -> Watcher {
        Watcher(self.bell.subscribe())
    }
}

pub struct WriteGuard<'a, T> {
    /// Only None while it's dropped.
    value: Option<RwLockWriteGuard<'a, T>>,
    bell: &'a watch::Sender<()>,
    changed: bool,
}

const HELD: &str = "it's held until the guard is dropped";

impl<T> Deref for WriteGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value.as_ref().expect(HELD)
    }
}

impl<T> DerefMut for WriteGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.changed = true;
        self.value.as_mut().expect(HELD)
    }
}

impl<T> Drop for WriteGuard<'_, T> {
    fn drop(&mut self) {
        // First, or those we wake would have to wait for it
        self.value = None;
        if self.changed {
            self.bell.send_replace(());
        }
    }
}

pub struct Watcher(watch::Receiver<()>);

impl Watcher {
    /// Waits for a change since the last time, or since `watch`. To miss nothing, read after this and not
    /// before. If the caller gives up waiting, nothing is lost.
    pub async fn changed(&mut self) {
        if self.0.changed().await.is_err() {
            // Without the lock, there are no more changes
            std::future::pending::<()>().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;

    fn rang(watcher: &mut Watcher) -> bool {
        watcher.changed().now_or_never().is_some()
    }

    #[test]
    fn a_change_gives_a_new_version() {
        let mut value = Versioned::new(1);
        let first = value.version();
        *value.write() = 2;
        assert_eq!(*value, 2);
        assert_ne!(value.version(), first);
    }

    #[test]
    fn looking_doesnt() {
        let mut value = Versioned::new(1);
        let first = value.version();
        assert_eq!(*value.write(), 1);
        assert_eq!(value.version(), first);
    }

    #[test]
    fn setting_the_same_doesnt() {
        let mut value = Versioned::new(1);
        let first = value.version();
        value.set(1);
        assert_eq!(value.version(), first);
        value.set(2);
        assert_eq!(*value, 2);
        assert_ne!(value.version(), first);
    }

    #[test]
    fn a_version_covers_what_is_inside() {
        let mut whole = Versioned::new((0, Versioned::new(0)));
        let (outer, inner) = (whole.version(), whole.1.version());
        *whole.write().1.write() = 1;
        assert_ne!(whole.version(), outer);
        assert_ne!(whole.1.version(), inner);

        let (outer, inner) = (whole.version(), whole.1.version());
        whole.write().0 = 1;
        assert_ne!(whole.version(), outer);
        assert_eq!(whole.1.version(), inner, "it isn't what changed");
    }

    #[test]
    fn nothing_has_the_version_of_something_before_it() {
        let versions = (0..1000).map(|_| Versioned::new(()).version());
        let versions: std::collections::HashSet<_> = versions.collect();
        assert_eq!(versions.len(), 1000);
    }

    #[test]
    fn several_changes_ring_once() {
        let lock = WatchLock::new((0, 0));
        let mut watcher = lock.watch();
        assert!(!rang(&mut watcher));
        let mut both = lock.write();
        both.0 = 1;
        both.1 = 1;
        assert!(!rang(&mut watcher), "it isn't finished");
        drop(both);
        assert!(rang(&mut watcher));
        assert!(!rang(&mut watcher));
        assert_eq!(*lock.read(), (1, 1));
    }

    #[test]
    fn looking_doesnt_ring() {
        let lock = WatchLock::new(1);
        let mut watcher = lock.watch();
        assert_eq!(*lock.write(), 1);
        assert!(!rang(&mut watcher));
    }

    #[test]
    fn a_change_before_waiting_isnt_missed() {
        let lock = WatchLock::new(0);
        let (mut early, mut other) = (lock.watch(), lock.watch());
        *lock.write() = 1;
        assert!(rang(&mut early));
        assert!(rang(&mut other), "each hears of it");
        assert!(!rang(&mut lock.watch()), "that was before it watched");
    }

    #[test]
    fn a_panic_doesnt_break_it() {
        let lock = WatchLock::new(0);
        let mut watcher = lock.watch();
        let panics = catch_unwind(AssertUnwindSafe(|| {
            let mut value = lock.write();
            *value = 1;
            panic!("while it's locked");
        }));
        assert!(panics.is_err());
        assert!(rang(&mut watcher));
        *lock.write() += 1;
        assert_eq!(*lock.read(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn watchers_always_see_the_last_change() {
        let lock = Arc::new(WatchLock::new((0, 0)));
        let watch = |lock: Arc<WatchLock<(u32, u32)>>| async move {
            let mut watcher = lock.watch();
            loop {
                let (a, b) = *lock.read();
                assert_eq!(a, b, "half a change");
                if a == 4000 {
                    break;
                }
                watcher.changed().await;
            }
        };
        let watchers = Vec::from_iter((0..4).map(|_| tokio::spawn(watch(lock.clone()))));
        let writers = Vec::from_iter((0..4).map(|_| {
            let lock = lock.clone();
            tokio::spawn(async move {
                for _ in 0..1000 {
                    {
                        let mut both = lock.write();
                        both.0 += 1;
                        both.1 += 1;
                    }
                    tokio::task::yield_now().await;
                }
            })
        }));
        for task in writers.into_iter().chain(watchers) {
            let done = tokio::time::timeout(std::time::Duration::from_secs(10), task);
            done.await
                .expect("a watcher missed the last change")
                .unwrap();
        }
    }
}
