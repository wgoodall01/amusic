//! Configuration, loaded from `config.toml` in the app directory.
//!
//! ```toml
//! [server]
//! listen = "127.0.0.1:3000"
//! jwt_secret = "change me"          # optional; random per run when absent
//!
//! [[auth]]
//! api_key = "s3cret"                # usable as `Authorization: Bearer s3cret`
//! access = "read"
//!
//! [[auth]]
//! username = "dad"                  # POST /api/auth/token for a JWT
//! password = "hunter2"
//! access = "read_write"
//! ```

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ctx::Access;

pub const CONFIG_FILE: &str = "config.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,
    /// Who may use the API. Each entry is an API key or a username/password pair.
    #[serde(default)]
    pub auth: Vec<AuthEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    /// Address to listen on.
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,
    /// Secret for signing tokens. When absent a random one is made at startup, so tokens
    /// stop working when the server restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jwt_secret: Option<String>,
}

fn default_listen() -> SocketAddr {
    ([127, 0, 0, 1], 3000).into()
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen: default_listen(),
            jwt_secret: None,
        }
    }
}

/// One credential and what it may do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthEntry {
    #[serde(flatten)]
    pub credential: Credential,
    pub access: Access,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Credential {
    /// A bearer token in its own right.
    ApiKey { api_key: String },
    /// Exchanged for a JWT at `POST /api/auth/token`.
    Password { username: String, password: String },
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}

impl Config {
    /// Read and validate a TOML config file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.display().to_string(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Parse and validate TOML text.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Config = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let mut users = HashSet::new();
        let mut keys = HashSet::new();
        for (i, entry) in self.auth.iter().enumerate() {
            match &entry.credential {
                Credential::ApiKey { api_key } => {
                    if api_key.is_empty() {
                        return Err(ConfigError::Invalid(format!(
                            "auth entry {} has an empty api_key",
                            i + 1
                        )));
                    }
                    if !keys.insert(api_key) {
                        return Err(ConfigError::Invalid(format!(
                            "auth entry {} repeats an api_key",
                            i + 1
                        )));
                    }
                }
                Credential::Password { username, password } => {
                    if username.is_empty() || password.is_empty() {
                        return Err(ConfigError::Invalid(format!(
                            "auth entry {} has an empty username or password",
                            i + 1
                        )));
                    }
                    if !users.insert(username) {
                        return Err(ConfigError::Invalid(format!(
                            "auth entry {} repeats username {username:?}",
                            i + 1
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// The entry for a username, if any.
    pub fn user(&self, username: &str) -> Option<(&str, &AuthEntry)> {
        self.auth.iter().find_map(|e| match &e.credential {
            Credential::Password {
                username: u,
                password,
            } if u == username => Some((password.as_str(), e)),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_documented_shape() {
        let c = Config::parse(
            r#"
            [server]
            listen = "0.0.0.0:8080"
            jwt_secret = "x"

            [[auth]]
            api_key = "k"
            access = "read"

            [[auth]]
            username = "dad"
            password = "pw"
            access = "read_write"
            "#,
        )
        .unwrap();
        assert_eq!(c.server.listen.port(), 8080);
        assert_eq!(c.auth.len(), 2);
        assert_eq!(c.auth[0].access, Access::Read);
        assert_eq!(
            c.auth[1].credential,
            Credential::Password {
                username: "dad".into(),
                password: "pw".into()
            }
        );
        assert_eq!(c.user("dad").unwrap().0, "pw");
        assert!(c.user("mum").is_none());
    }

    #[test]
    fn defaults_and_validation() {
        let c = Config::parse("").unwrap();
        assert_eq!(c.server.listen.port(), 3000);
        assert!(c.auth.is_empty());
        assert!(Config::parse("[[auth]]\napi_key = \"\"\naccess = \"read\"").is_err());
        assert!(Config::parse("[[auth]]\nusername = \"a\"\npassword = \"b\"\naccess = \"read\"\n[[auth]]\nusername = \"a\"\npassword = \"c\"\naccess = \"read\"").is_err());
        assert!(Config::parse("[[auth]]\napi_key = \"k\"\naccess = \"admin\"").is_err());
        assert!(Config::parse("[server]\nport = 1").is_err());
    }
}
