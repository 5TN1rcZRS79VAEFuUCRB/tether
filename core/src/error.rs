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
    #[error("Encryption failed: {0}")]
    Crypto(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0} wasn't found")]
    NotFound(String),
    /// A verified contact's identity key changed; they must be verified again.
    #[error("{0}'s safety number changed. Compare it again before sending.")]
    KeyChanged(String),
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
    /// reached or is in trouble. It may also have done what was asked, with
    /// only its answer lost.
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::Network(_) | Self::Server { status: 500.., .. })
    }

    pub(crate) fn crypto(error: impl std::fmt::Display) -> Self {
        Self::Crypto(error.to_string())
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::clock_message;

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
