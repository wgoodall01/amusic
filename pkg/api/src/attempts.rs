//! Slows down whoever is guessing passwords and PINs.

use crate::error::{Error, Result};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash, RandomState};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// How many wrong ones there can be at once.
const MAX: f64 = 10.0;
/// How long until all of those are forgotten, a little at a time.
const PERIOD: Duration = Duration::from_secs(60);

/// A leaky bucket for each user, for their password and PIN together. It's only in memory.
#[derive(Default)]
pub struct Attempts {
    /// By a hash, so that a long email takes no more room than a short one.
    buckets: Mutex<HashMap<u64, Bucket>>,
    hasher: RandomState,
}

struct Bucket {
    level: f64,
    at: Instant,
}

impl Bucket {
    fn level(&self, now: Instant) -> f64 {
        let leaked = (now - self.at).as_secs_f64() / PERIOD.as_secs_f64() * MAX;
        (self.level - leaked).max(0.0)
    }
}

impl Attempts {
    /// Runs a check of somebody's password or PIN, unless too many have failed lately. One that
    /// succeeds doesn't count. One that's still running does, so that many at once don't get past.
    pub async fn limit(
        &self,
        who: impl Hash,
        check: impl Future<Output = Result<bool>>,
    ) -> Result<bool> {
        let who = self.hasher.hash_one(who);
        if !self.add(who, 1.0) {
            return Err(Error::TooManyAttempts);
        }
        let ok = check.await?;
        if ok {
            self.add(who, -1.0);
        }
        Ok(ok)
    }

    /// Whether there was room.
    fn add(&self, who: u64, count: f64) -> bool {
        let now = Instant::now();
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.retain(|_, bucket| bucket.level(now) > 0.0);
        let level = buckets.get(&who).map_or(0.0, |bucket| bucket.level(now)) + count;
        if level > MAX {
            return false;
        }
        buckets.insert(who, Bucket { level, at: now });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_so_many_can_be_wrong() {
        let attempts = Attempts::default();
        let wrong = async |who: &str| attempts.limit(who, async { Ok(false) }).await;
        let right = async |who: &str| attempts.limit(who, async { Ok(true) }).await;
        for _ in 0..50 {
            assert!(right("ada").await.unwrap());
        }
        for _ in 0..10 {
            assert!(!wrong("ada").await.unwrap());
        }
        // Not even the right one, but others can go on
        assert!(matches!(right("ada").await, Err(Error::TooManyAttempts)));
        assert!(right("bob").await.unwrap());

        // One more every six seconds
        tokio::time::advance(Duration::from_millis(6100)).await;
        assert!(!wrong("ada").await.unwrap());
        assert!(matches!(wrong("ada").await, Err(Error::TooManyAttempts)));

        tokio::time::advance(PERIOD).await;
        assert!(right("ada").await.unwrap());
        assert!(attempts.buckets.lock().unwrap().len() <= 1);
    }
}
