//! What the app does, with a module for each kind of thing. The rules are here: who may do what,
//! and what has to stay true.
//!
//! - A public function does something whole, in a transaction of its own. Functions that are part
//!   of something bigger take a transaction, and are only for other services.
//! - The last argument is a `&Ctx`, or to write, a `&mut Ctx`. A function that takes an `App` instead
//!   is Weird: it runs before anybody has logged in.
//! - Only one service writes to a table: `session` to sessions, `api_key` to API keys, `config` to
//!   settings, and `user` to users and passwords. `user` and `api_key` each write the permissions of
//!   their own. The exception is `password_reset`, whose links change a user before anybody logs in.

pub mod api_key;
pub mod attr;
pub mod config;
pub mod library;
pub mod log;
pub mod media;
pub mod password_reset;
pub mod player;
pub mod rec;
pub mod related;
pub mod session;
pub mod system;
pub mod tag;
#[cfg(test)]
mod tests;
pub mod user;
pub mod user_pin;
pub mod work;

use crate::error::{Error, Result};
use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Deserializer};

/// A secret of 40 characters, prefix included.
fn new_secret(prefix: &str) -> String {
    let random = Alphanumeric.sample_string(&mut rand::rng(), 40 - prefix.len());
    format!("{prefix}{random}")
}

/// Tells null, which is a new value, from what's absent, and stays the same.
fn nullable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    from: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(from).map(Some)
}

fn valid_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("The name can't be empty"));
    }
    Ok(name.to_string())
}
