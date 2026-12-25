use anyhow::{Context, Result};
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::PathBuf;

/// Read from environment variables of the same names, in upper case.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct Config {
    /// Where to listen.
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,

    /// The folder that holds the library. The server writes here.
    pub app_dir: PathBuf,

    /// The folder that holds the music. The server only reads it.
    pub media_dir: PathBuf,
}

fn default_listen() -> SocketAddr {
    ([127, 0, 0, 1], 8000).into()
}

impl Config {
    pub fn try_from_env() -> Result<Config> {
        Self::from_vars(std::env::vars())
    }

    fn from_vars(vars: impl Iterator<Item = (String, String)>) -> Result<Config> {
        let vars = vars
            .map(|(k, v)| (k, serde_json::Value::String(v)))
            .collect();
        serde_json::from_value(vars)
            .context("Failed to read the configuration from the environment")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(vars: &[(&str, &str)]) -> Result<Config> {
        Config::from_vars(vars.iter().map(|(k, v)| (k.to_string(), v.to_string())))
    }

    #[test]
    fn reads_the_environment() {
        let config = parse(&[("APP_DIR", "/a"), ("MEDIA_DIR", "/m"), ("HOME", "/")]).unwrap();
        assert_eq!(config.listen.to_string(), "127.0.0.1:8000");
        assert_eq!(config.app_dir, PathBuf::from("/a"));
        assert!(parse(&[("APP_DIR", "/a")]).is_err());
        assert!(parse(&[("APP_DIR", "/a"), ("MEDIA_DIR", "/m"), ("LISTEN", "nope")]).is_err());
    }
}
