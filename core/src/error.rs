use tether_proto::ErrorBody;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server said no.
    #[error("{message}")]
    Server {
        status: u16,
        code: String,
        message: String,
        current_epoch: Option<u64>,
    },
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
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn server(status: u16, body: ErrorBody) -> Self {
        Self::Server {
            status,
            code: body.code,
            message: body.message,
            current_epoch: body.current_epoch,
        }
    }

    /// The server code, such as `stale_epoch`, if this is a server error.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Server { code, .. } => Some(code),
            _ => None,
        }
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
