//! Settings, which admins can change while the server runs. This is the list of all there are. The
//! `config` table has the ones that differ from their defaults.
//!
//! To add one, write a type that only accepts good values, implement `Setting`, and list it in
//! `SETTINGS`. Read it with `App::setting`.

use crate::model::LibraryId;
use chrono::TimeDelta;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A type of its own for each setting. Its default is what an unset one has, and what fails to
/// deserialize can't be saved.
pub trait Setting: Default + Serialize + DeserializeOwned {
    const ID: &'static str;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
}

pub const SETTINGS: &[SettingInfo] = &[
    SettingInfo::of::<FavoriteLibrary>(),
    SettingInfo::of::<PasswordResetExpiry>(),
    SettingInfo::of::<SessionExpiry>(),
];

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

/// The library that the web app opens first. It may be gone.
#[derive(Default, PartialEq, Serialize, Deserialize)]
pub struct FavoriteLibrary(pub Option<LibraryId>);

impl Setting for FavoriteLibrary {
    const ID: &'static str = "library.favorite";
    const NAME: &'static str = "Favorite library";
    const DESCRIPTION: &'static str = "The id of the library that opens first.";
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
        assert!((SettingInfo::find("library.favorite").unwrap().check)(&json!("x")).is_err());
    }
}
