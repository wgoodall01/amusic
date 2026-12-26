//! Settings, which admins can change while the server runs. This is the list of all there are. The
//! `config` table has the ones that differ from their defaults.
//!
//! To add one, write a type that only accepts good values, implement `Setting`, and list it in
//! `SETTINGS`. Read it with `App::setting`.

use crate::db::AppReadTxn;
use crate::error::Result as AppResult;
use crate::model::LibraryId;
use crate::{repo, sonos};
use chrono::TimeDelta;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::path::Path;

/// A type of its own for each setting. Its default is what an unset one has, and what fails to
/// deserialize can't be saved.
pub trait Setting: Default + Serialize + DeserializeOwned {
    const ID: &'static str;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
}

pub const SETTINGS: &[SettingInfo] = &[
    SettingInfo::of::<ApiHost>(),
    SettingInfo::of::<ApiPort>(),
    SettingInfo::of::<DefaultMediaDir>(),
    SettingInfo::of::<FavoriteLibrary>(),
    SettingInfo::of::<SonosBootstrapHost>(),
    SettingInfo::of::<SonosDiscovery>(),
    SettingInfo::of::<PasswordResetExpiry>(),
    SettingInfo::of::<SessionExpiry>(),
];

/// It's the default if there's a value that isn't valid: saving one is impossible, but it may be from
/// an older version, or changed by hand.
pub async fn read<T: Setting>(txn: &AppReadTxn) -> AppResult<T> {
    let row = repo::config::get(T::ID, txn).await?;
    let value = row.and_then(|row| serde_json::from_value(row.value).ok());
    Ok(value.unwrap_or_default())
}

/// A setting, without its type.
pub struct SettingInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub default: fn() -> Value,
    /// Says what's wrong with a value.
    pub check: fn(&Value) -> Result<(), String>,
}

impl SettingInfo {
    const fn of<T: Setting>() -> Self {
        Self {
            id: T::ID,
            name: T::NAME,
            description: T::DESCRIPTION,
            default: || serde_json::json!(T::default()),
            check: |value| match T::deserialize(value) {
                Ok(_) => Ok(()),
                Err(error) => Err(error.to_string()),
            },
        }
    }

    pub fn find(id: &str) -> Option<&'static Self> {
        SETTINGS.iter().find(|setting| setting.id == id)
    }
}

/// What this server calls itself to other devices, if not by its IP address.
#[derive(Default, Serialize, Deserialize)]
#[serde(try_from = "Option<String>")]
pub struct ApiHost(Option<String>);

impl ApiHost {
    pub fn get(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

impl TryFrom<Option<String>> for ApiHost {
    type Error = &'static str;

    fn try_from(host: Option<String>) -> Result<Self, Self::Error> {
        if let Some(host) = &host {
            // With a port or anything else, the host in the URL isn't all of it
            let url = reqwest::Url::parse(&format!("http://{host}"));
            let is_host = |url: reqwest::Url| {
                url.host_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(host))
            };
            if !url.is_ok_and(is_host) {
                return Err(
                    "it has to be a name or an IP address, such as music.example.com, \
                            without http:// or a port",
                );
            }
        }
        Ok(Self(host))
    }
}

impl Setting for ApiHost {
    const ID: &'static str = "api.host";
    const NAME: &'static str = "Server host";
    const DESCRIPTION: &'static str = "The name or IP address by which speakers reach this server. \
        They look a name up in your network's DNS, so one that ends in .local may not work. If it's not set, they get the server's IP address.";
}

/// Goes with `ApiHost`.
#[derive(Default, Serialize, Deserialize)]
pub struct ApiPort(pub Option<NonZeroU16>);

impl Setting for ApiPort {
    const ID: &'static str = "api.port";
    const NAME: &'static str = "Server port";
    const DESCRIPTION: &'static str = "The port on which speakers reach this server. If it's not set, \
        they get the one that the server was started with, which is 8080 in the container.";
}

/// `App::default_media_dir` knows what it is if it's not set.
#[derive(Default, Serialize, Deserialize)]
#[serde(try_from = "Option<String>")]
pub struct DefaultMediaDir(Option<String>);

impl DefaultMediaDir {
    pub fn get(&self) -> Option<&Path> {
        self.0.as_deref().map(Path::new)
    }
}

impl TryFrom<Option<String>> for DefaultMediaDir {
    type Error = &'static str;

    fn try_from(folder: Option<String>) -> Result<Self, Self::Error> {
        let folder = Self(folder);
        if folder.get().is_some_and(|folder| !folder.is_absolute()) {
            return Err("it has to be a whole path, such as /data/media");
        }
        Ok(folder)
    }
}

impl Setting for DefaultMediaDir {
    const ID: &'static str = "library.default_media_dir";
    const NAME: &'static str = "Default music folder";
    const DESCRIPTION: &'static str = "The folder on the server where it looks for the music of a library \
        that has no music folder yet. If it's not set, that's the folder \"media\" beside the server's own, \
        which is /data/media in the container.";
}

/// The library that the web app opens first. It may be gone.
#[derive(Default, PartialEq, Serialize, Deserialize)]
pub struct FavoriteLibrary(pub Option<LibraryId>);

impl Setting for FavoriteLibrary {
    const ID: &'static str = "library.favorite";
    const NAME: &'static str = "Favorite library";
    const DESCRIPTION: &'static str = "The id of the library that opens first.";
}

/// One speaker, which knows of all the others.
#[derive(Default, Serialize, Deserialize)]
#[serde(try_from = "Option<String>")]
pub struct SonosBootstrapHost(Option<String>);

impl SonosBootstrapHost {
    pub fn address(&self) -> Option<SocketAddr> {
        sonos::parse_address(self.0.as_deref()?)
    }
}

impl TryFrom<Option<String>> for SonosBootstrapHost {
    type Error = &'static str;

    fn try_from(host: Option<String>) -> Result<Self, Self::Error> {
        let host = Self(host);
        if host.0.is_some() && host.address().is_none() {
            return Err("it has to be an IP address, such as 192.168.1.20");
        }
        Ok(host)
    }
}

impl Setting for SonosBootstrapHost {
    const ID: &'static str = "media_player.sonos.bootstrap_host";
    const NAME: &'static str = "Speaker address";
    const DESCRIPTION: &'static str =
        "The IP address of any one Sonos speaker, if amusic can't find them by itself.";
}

#[derive(Serialize, Deserialize)]
pub struct SonosDiscovery(pub bool);

impl Default for SonosDiscovery {
    fn default() -> Self {
        Self(true)
    }
}

impl Setting for SonosDiscovery {
    const ID: &'static str = "media_player.sonos.discovery";
    const NAME: &'static str = "Look for speakers";
    const DESCRIPTION: &'static str = "Whether to look for Sonos speakers on the network. If not, amusic \
        only knows the one in media_player.sonos.bootstrap_host, and the others that it knows of.";
}

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
/// Any less for a session, and nobody could stay logged in for long enough to put it right.
const MIN_EXPIRY: i64 = 5 * MINUTE;
const MAX_EXPIRY: i64 = 100 * 365 * 24 * HOUR;

macro_rules! expiry {
    ($name:ident, $default:expr, $id:literal, $label:literal, $description:literal) => {
        #[derive(Serialize, Deserialize)]
        #[serde(try_from = "i64")]
        pub struct $name(i64);

        impl $name {
            pub fn get(&self) -> TimeDelta {
                TimeDelta::milliseconds(self.0)
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self($default)
            }
        }

        impl TryFrom<i64> for $name {
            type Error = String;

            fn try_from(ms: i64) -> Result<Self, String> {
                if (MIN_EXPIRY..=MAX_EXPIRY).contains(&ms) {
                    Ok(Self(ms))
                } else {
                    Err(format!(
                        "it has to be from {MIN_EXPIRY} (5 minutes) to {MAX_EXPIRY} (100 years)"
                    ))
                }
            }
        }

        impl Setting for $name {
            const ID: &'static str = $id;
            const NAME: &'static str = $label;
            const DESCRIPTION: &'static str = $description;
        }
    };
}

expiry!(
    SessionExpiry,
    24 * HOUR,
    "session.expiry_ms",
    "Session expiry",
    "How long someone stays logged in after they last used the app, in milliseconds."
);
expiry!(
    PasswordResetExpiry,
    48 * HOUR,
    "password_reset.expiry_ms",
    "Link expiry",
    "How long a new link to accept an invitation or reset a password works, in milliseconds."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_are_valid_and_ids_are_unique() {
        for (i, setting) in SETTINGS.iter().enumerate() {
            assert_eq!((setting.check)(&(setting.default)()), Ok(()));
            assert!(SETTINGS[..i].iter().all(|other| other.id < setting.id));
        }
    }

    #[test]
    fn bad_values_say_why() {
        let check = SettingInfo::find("session.expiry_ms").unwrap().check;
        assert_eq!(check(&json!(3_600_000)), Ok(()));
        assert!(check(&json!(1)).unwrap_err().contains("5 minutes"));
        assert!(check(&json!("soon")).unwrap_err().contains("invalid type"));
        let check = SettingInfo::find("media_player.sonos.bootstrap_host")
            .unwrap()
            .check;
        assert_eq!(check(&json!("192.0.2.7")), Ok(()));
        assert_eq!(check(&json!("192.0.2.7:1500")), Ok(()));
        assert!(check(&json!("kitchen")).unwrap_err().contains("IP address"));
        let check = SettingInfo::find("api.host").unwrap().check;
        for good in ["music.example.com", "NAS", "192.0.2.7"] {
            assert_eq!(check(&json!(good)), Ok(()));
        }
        for bad in [
            "",
            "http://nas",
            "nas:80",
            "nas/",
            "me@nas",
            "a nas",
            "8080",
        ] {
            assert!(check(&json!(bad)).is_err(), "{bad}");
        }
        let check = SettingInfo::find("library.default_media_dir")
            .unwrap()
            .check;
        assert_eq!(check(&json!("/music")), Ok(()));
        assert!(check(&json!("music")).is_err());
        let check = SettingInfo::find("api.port").unwrap().check;
        assert_eq!(check(&json!(9000)), Ok(()));
        assert!(check(&json!(0)).is_err() && check(&json!(65536)).is_err());
        assert!((SettingInfo::find("library.favorite").unwrap().check)(&json!("x")).is_err());
    }
}
