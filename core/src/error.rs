use tether_proto::ErrorBody;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server said no.
    #[error("{message}")]
    Server { status: u16, code: String, message: String, current_epoch: Option<u64> },
    #[error("Couldn't reach the server: {0}")]
    Network(String),
    #[error("Local storage failed: {0}")]
    Storage(String),
    /// The database can't be read or written right now: the disk is full,
    /// say. Nothing is wrong with what was to be stored.
    #[error("Local storage isn't available: {0}")]
    StorageUnavailable(String),
    /// There's a database, but this key doesn't open it.
    #[error(
        "The messages stored here can't be opened. They were copied from another device, whose key stayed there, \
         or the file is damaged."
    )]
    Unreadable,
    #[error("Encryption failed: {0}")]
    Crypto(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0} wasn't found")]
    NotFound(String),
    /// A verified contact's identity key changed; they must be verified again.
    #[error("{0}'s safety number changed. Compare it again before sending.")]
    KeyChanged(String),
    /// This device lost track of a group, and waits to be put back into it
    /// (see behind.rs).
    #[error("This device missed something in this chat and is being added to it again. Try again later.")]
    Behind,
    /// This device's clock is this many seconds ahead of the server's
    /// (negative: behind), too far for encryption to work.
    #[error("{}", clock_message(*.0))]
    ClockWrong(i64),
}

/// What to tell someone whose clock is `skew` seconds off.
pub fn clock_message(skew: i64) -> String {
    let minutes = skew.unsigned_abs().div_ceil(60);
    let amount = if minutes >= 90 {
        let hours = (minutes + 30) / 60;
        format!("{hours} hour{}", if hours == 1 { "" } else { "s" })
    } else {
        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
    };
    let direction = if skew > 0 { "ahead" } else { "behind" };
    format!("Your clock is {amount} {direction}. Turn on automatic date and time so encryption works.")
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn server(status: u16, body: ErrorBody) -> Self {
        Self::Server { status, code: body.code, message: body.message, current_epoch: body.current_epoch }
    }

    /// The server code, such as `stale_epoch`, if this is a server error.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Server { code, .. } => Some(code),
            _ => None,
        }
    }

    /// Whether trying again later may well work: the server couldn't be
    /// reached or is in trouble, or this device's storage is. The server may
    /// also have done what was asked, with only its answer lost.
    pub fn is_temporary(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::Server { status: 500.., .. } | Self::StorageUnavailable(_) | Self::Behind
        )
    }

    /// From OpenMLS, whose errors say only in their details that it was the
    /// database that failed.
    pub(crate) fn crypto(error: impl std::fmt::Display + std::fmt::Debug) -> Self {
        let details = format!("{error:?}");
        if UNAVAILABLE.iter().any(|code| details.contains(&format!("code: {code:?},"))) {
            return Self::StorageUnavailable(error.to_string());
        }
        Self::Crypto(error.to_string())
    }
}

/// What SQLite says when it isn't about what was asked.
const UNAVAILABLE: [rusqlite::ErrorCode; 7] = [
    rusqlite::ErrorCode::DatabaseBusy,
    rusqlite::ErrorCode::DatabaseLocked,
    rusqlite::ErrorCode::DiskFull,
    rusqlite::ErrorCode::SystemIoFailure,
    rusqlite::ErrorCode::CannotOpen,
    rusqlite::ErrorCode::ReadOnly,
    rusqlite::ErrorCode::OutOfMemory,
];

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(code) if UNAVAILABLE.contains(&code) => Self::StorageUnavailable(error.to_string()),
            _ => Self::Storage(error.to_string()),
        }
    }
}

/// People see why in plain words; the details, which come with an address
/// that would only confuse them, go to the log.
impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        let why = if error.is_connect() {
            "check your internet connection"
        } else if error.is_timeout() {
            "it took too long to answer"
        } else {
            "the connection broke off"
        };
        let mut details = error.to_string();
        let mut cause = std::error::Error::source(&error);
        while let Some(error) = cause {
            details = format!("{details}: {error}");
            cause = error.source();
        }
        tracing::debug!("{details}");
        Self::Network(why.into())
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, clock_message};

    #[tokio::test]
    async fn being_offline_is_said_in_plain_words() {
        let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let error = reqwest::get(format!("http://{nobody}/v1/health")).await.unwrap_err();
        assert_eq!(Error::from(error).to_string(), "Couldn't reach the server: check your internet connection");
    }

    #[test]
    fn clock_messages_read_naturally() {
        assert_eq!(
            clock_message(5 * 3600 + 20),
            "Your clock is 5 hours ahead. Turn on automatic date and time so encryption works."
        );
        assert!(clock_message(-3600).starts_with("Your clock is 60 minutes behind."));
        assert!(clock_message(-61).starts_with("Your clock is 2 minutes behind."));
        assert!(clock_message(95 * 60).starts_with("Your clock is 2 hours ahead."));
    }
}
