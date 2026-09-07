//! Credentials. An API key from the config is a bearer token as it stands; a username and
//! password are exchanged for a JWT at `POST /api/auth/token`, which then works as a bearer
//! token too. Tokens last [`TOKEN_TTL`].

use std::time::Duration;

use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::config::{Config, Credential};
use crate::ctx::Access;

/// How long a token issued by `POST /api/auth/token` is valid.
pub const TOKEN_TTL: Duration = Duration::from_secs(12 * 60 * 60);

/// Who a request is, once authenticated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    /// The username, or `api_key` for a key.
    pub subject: String,
    pub access: Access,
}

/// The claims inside a token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    /// The username.
    pub sub: String,
    pub access: Access,
    /// Issued at, seconds since the epoch.
    pub iat: u64,
    /// Expires at, seconds since the epoch.
    pub exp: u64,
}

/// A freshly issued token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedToken {
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

/// Signing and verification keys for tokens.
pub struct Jwt {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
}

impl std::fmt::Debug for Jwt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jwt").finish_non_exhaustive()
    }
}

impl Jwt {
    pub fn new(secret: &[u8]) -> Self {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 5;
        Self {
            encoding: EncodingKey::from_secret(secret),
            decoding: DecodingKey::from_secret(secret),
            validation,
        }
    }

    /// Keys from the configured secret, or a random one for this run.
    pub fn from_config(config: &Config) -> Self {
        match &config.server.jwt_secret {
            Some(secret) => Self::new(secret.as_bytes()),
            None => {
                let mut secret = Vec::with_capacity(32);
                secret.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
                secret.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
                Self::new(&secret)
            }
        }
    }

    pub fn issue(
        &self,
        subject: &str,
        access: Access,
    ) -> Result<IssuedToken, jsonwebtoken::errors::Error> {
        let now = Utc::now();
        let expires_at = now + TOKEN_TTL;
        let claims = Claims {
            sub: subject.to_owned(),
            access,
            iat: now.timestamp() as u64,
            exp: expires_at.timestamp() as u64,
        };
        let token = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)?;
        Ok(IssuedToken { token, expires_at })
    }

    pub fn verify(&self, token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
        Ok(jsonwebtoken::decode::<Claims>(token, &self.decoding, &self.validation)?.claims)
    }
}

fn eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// Check a username and password against the config.
pub fn login(config: &Config, username: &str, password: &str) -> Option<Principal> {
    // Compare against every entry so the time taken does not say which usernames exist.
    let mut found = None;
    for entry in &config.auth {
        if let Credential::Password {
            username: u,
            password: p,
        } = &entry.credential
        {
            let ok = eq(u, username) & eq(p, password);
            if ok {
                found = Some(Principal {
                    subject: u.clone(),
                    access: entry.access,
                });
            }
        }
    }
    found
}

/// Authenticate a bearer token: an API key from the config, or a JWT.
pub fn authenticate(config: &Config, jwt: &Jwt, token: &str) -> Option<Principal> {
    let mut found = None;
    for entry in &config.auth {
        if let Credential::ApiKey { api_key } = &entry.credential
            && eq(api_key, token)
        {
            found = Some(Principal {
                subject: "api_key".into(),
                access: entry.access,
            });
        }
    }
    if found.is_some() {
        return found;
    }
    let claims = jwt.verify(token).ok()?;
    // A user removed from the config, or whose access changed, loses the token's power.
    let (_, entry) = config.user(&claims.sub)?;
    Some(Principal {
        subject: claims.sub,
        access: entry.access,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::parse(
            r#"
            [server]
            jwt_secret = "test"
            [[auth]]
            api_key = "key-ro"
            access = "read"
            [[auth]]
            username = "dad"
            password = "pw"
            access = "read_write"
            "#,
        )
        .unwrap()
    }

    #[test]
    fn keys_and_passwords() {
        let c = config();
        let jwt = Jwt::from_config(&c);
        assert_eq!(
            authenticate(&c, &jwt, "key-ro").unwrap().access,
            Access::Read
        );
        assert!(authenticate(&c, &jwt, "key-r").is_none());
        assert!(authenticate(&c, &jwt, "not a token").is_none());
        assert_eq!(login(&c, "dad", "pw").unwrap().access, Access::ReadWrite);
        assert!(login(&c, "dad", "pW").is_none());
        assert!(login(&c, "mum", "pw").is_none());
        assert!(login(&c, "key-ro", "key-ro").is_none());
    }

    #[test]
    fn tokens_round_trip_and_follow_the_config() {
        let c = config();
        let jwt = Jwt::from_config(&c);
        let issued = jwt.issue("dad", Access::ReadWrite).unwrap();
        assert!(issued.expires_at > Utc::now() + chrono::Duration::hours(11));
        let claims = jwt.verify(&issued.token).unwrap();
        assert_eq!(claims.sub, "dad");
        assert_eq!(
            authenticate(&c, &jwt, &issued.token).unwrap(),
            Principal {
                subject: "dad".into(),
                access: Access::ReadWrite
            }
        );

        // Signed with a different secret: rejected.
        let other = Jwt::new(b"other");
        assert!(authenticate(&c, &other, &issued.token).is_none());

        // Access comes from the config at verification time, not from the token.
        let mut demoted = c.clone();
        demoted.auth[1].access = Access::Read;
        assert_eq!(
            authenticate(&demoted, &jwt, &issued.token).unwrap().access,
            Access::Read
        );
        let mut removed = c.clone();
        removed.auth.truncate(1);
        assert!(authenticate(&removed, &jwt, &issued.token).is_none());
    }

    #[test]
    fn expired_tokens_are_rejected() {
        let jwt = Jwt::new(b"s");
        let now = Utc::now().timestamp() as u64;
        let claims = Claims {
            sub: "dad".into(),
            access: Access::Read,
            iat: now - 100_000,
            exp: now - 60,
        };
        let token = jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(b"s"),
        )
        .unwrap();
        assert!(jwt.verify(&token).is_err());
    }
}
