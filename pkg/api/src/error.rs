use crate::context::Permission;
use crate::libraries::LibraryProblem;

/// Why something couldn't be done. It knows nothing of HTTP: `api::error` picks the status codes.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("That isn't a valid value: {0}")]
    BadSetting(String),

    #[error("Log in first")]
    NotLoggedIn,
    #[error("The session or API key isn't valid")]
    WrongToken,
    #[error("The email or password is wrong")]
    WrongLogin,
    #[error("The PIN is wrong")]
    WrongPin,
    #[error("Too many attempts. Try again in a minute")]
    TooManyAttempts,
    #[error("Log in with your email instead")]
    NoHomeScreen,

    #[error("This needs the {0} permission")]
    Forbidden(Permission),
    #[error("An API key can't do this")]
    NotForApiKeys,
    #[error("The current password is wrong")]
    WrongPassword,

    #[error("No such {0}")]
    NotFound(&'static str),
    #[error("This link has expired, or has already been used")]
    WrongResetCode,

    #[error(transparent)]
    BadLibrary(LibraryProblem),

    #[error("There's an attribute with that slug already")]
    AttrTaken,
    #[error("Someone has that email already")]
    EmailTaken,
    #[error("The user is disabled. Enable them first")]
    UserDisabled,
    #[error("There has to be at least one admin who can log in with a password")]
    LastAdmin,
    #[error("There's a user already. Log in instead")]
    AlreadySetUp,

    #[error("The player is asleep, and has to be woken first")]
    PlayerAsleep,
    #[error("The player doesn't answer")]
    PlayerGone,
    #[error("The player can't do that now")]
    PlayerRefused,
    #[error("The server is stopping")]
    Stopping,
    #[error("The player is in another group now. Choose where to play again")]
    NotLeader,
    #[error("The player is on something without a queue, such as a TV")]
    PlayerHasNoQueue,
    #[error("Set the library's music folder first")]
    NoMusicFolder,

    /// Something broke. The causes are only for the log: they can name files and queries.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

macro_rules! internal {
    ($($error:ty),*) => {$(
        impl From<$error> for Error {
            fn from(error: $error) -> Self {
                Self::Internal(error.into())
            }
        }
    )*};
}

internal!(
    derepo::QueryError,
    derepo::SaveError,
    derepo::sqlite::Error,
    derepo::sqlite::rusqlite::Error,
    std::io::Error
);
