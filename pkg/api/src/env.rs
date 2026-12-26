use anyhow::{Context, Result};
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use std::net::SocketAddr;
use std::path::PathBuf;

/// Read from environment variables of the same names, in upper case.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct Env {
    /// Where to listen.
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,

    /// The folder that holds the library. The server writes here.
    pub app_dir: PathBuf,

    /// The folder that holds the music. The server only reads it.
    pub media_dir: PathBuf,

    /// The port that people open the app on, which speakers get their music from. Otherwise the one
    /// in `LISTEN`.
    #[serde(default, deserialize_with = "parsed")]
    pub public_port: Option<u16>,

    /// Where speakers get their music from, such as `http://192.0.2.10:8080`, if it isn't this
    /// computer's own address and `PUBLIC_PORT`.
    pub media_url: Option<String>,

    /// Whether to look for Sonos speakers on the network. Tests don't.
    #[serde(default = "yes", deserialize_with = "parsed")]
    pub sonos_discovery: bool,
}

fn yes() -> bool {
    true
}

/// A variable is always text, even for a number.
fn parsed<'de, T: DeserializeOwned, D: Deserializer<'de>>(from: D) -> Result<T, D::Error> {
    let text = String::deserialize(from)?;
    serde_json::from_str(&text).map_err(D::Error::custom)
}

fn default_listen() -> SocketAddr {
    ([127, 0, 0, 1], 8000).into()
}

impl Env {
    pub fn try_from_env() -> Result<Env> {
        Self::from_vars(std::env::vars())
    }

    fn from_vars(vars: impl Iterator<Item = (String, String)>) -> Result<Env> {
        let vars = vars
            .map(|(k, v)| (k, serde_json::Value::String(v)))
            .collect();
        serde_json::from_value(vars)
            .context("Failed to read the configuration from the environment")
    }
}

#[cfg(test)]
impl Env {
    /// With everything in one folder.
    pub fn test(dir: &std::path::Path) -> Self {
        Self {
            listen: ([127, 0, 0, 1], 0).into(),
            app_dir: dir.into(),
            media_dir: dir.into(),
            public_port: Some(8080),
            media_url: None,
            sonos_discovery: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(vars: &[(&str, &str)]) -> Result<Env> {
        Env::from_vars(vars.iter().map(|(k, v)| (k.to_string(), v.to_string())))
    }

    #[test]
    fn reads_the_environment() {
        let env = parse(&[("APP_DIR", "/a"), ("MEDIA_DIR", "/m"), ("HOME", "/")]).unwrap();
        assert_eq!(env.listen.to_string(), "127.0.0.1:8000");
        assert_eq!(env.app_dir, PathBuf::from("/a"));
        assert!(env.sonos_discovery && env.public_port.is_none());
        let more = [("PUBLIC_PORT", "3000"), ("SONOS_DISCOVERY", "false")];
        let env = parse(&[&[("APP_DIR", "/a"), ("MEDIA_DIR", "/m")], &more[..]].concat()).unwrap();
        assert!(!env.sonos_discovery && env.public_port == Some(3000));
        assert!(parse(&[("APP_DIR", "/a")]).is_err());
        assert!(parse(&[("APP_DIR", "/a"), ("MEDIA_DIR", "/m"), ("LISTEN", "nope")]).is_err());
    }
}
