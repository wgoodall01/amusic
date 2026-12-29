use crate::error::{Error, Result};
use std::sync::OnceLock;
use tokio::sync::Semaphore;

/// Low enough for the slow processor of a NAS.
const BCRYPT_COST: u32 = if cfg!(test) { 4 } else { 10 };
/// bcrypt ignores the rest.
const MAX_BYTES: usize = 72;
const MIN_CHARS: usize = 8;

/// Hashing is slow on purpose, so only this many at once.
static HASHING: Semaphore = Semaphore::const_new(2);

async fn hashing<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    let _permit = HASHING.acquire().await.map_err(anyhow::Error::from)?;
    let done = tokio::task::spawn_blocking(work).await;
    Ok(done.map_err(anyhow::Error::from)?)
}

/// Hashes a new password, if it's good enough.
pub async fn hash(password: String) -> Result<String> {
    if password.chars().count() < MIN_CHARS {
        return Err(Error::Invalid("The password needs at least 8 characters"));
    }
    if password.len() > MAX_BYTES {
        return Err(Error::Invalid("The password can't be longer than 72 bytes"));
    }
    hash_any(password).await
}

/// Hashes a new PIN, if it's one.
pub async fn hash_pin(pin: String) -> Result<String> {
    if !(4..=12).contains(&pin.len()) || !pin.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::Invalid("A PIN has from 4 to 12 digits"));
    }
    hash_any(pin).await
}

async fn hash_any(secret: String) -> Result<String> {
    let hash = hashing(move || bcrypt::hash(secret, BCRYPT_COST)).await?;
    Ok(hash.map_err(anyhow::Error::from)?)
}

/// Without a hash the answer is no, but takes as long, so as not to tell which users exist.
pub async fn verify(password: String, hash: Option<String>) -> Result<bool> {
    static NOBODY: OnceLock<String> = OnceLock::new();
    let ok = hashing(move || {
        let nobody = || bcrypt::hash("", BCRYPT_COST).expect("the cost is valid");
        let known = hash.as_deref();
        let hash = known.unwrap_or_else(|| NOBODY.get_or_init(nobody));
        let same = bcrypt::verify(&password, hash)?;
        // A longer password can't have been set, but bcrypt would take it for its first 72 bytes
        Ok::<_, bcrypt::BcryptError>(same && known.is_some() && password.len() <= MAX_BYTES)
    });
    Ok(ok.await?.map_err(anyhow::Error::from)?)
}
