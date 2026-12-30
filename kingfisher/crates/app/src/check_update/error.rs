//! Failure of an update check.

use std::time::Duration;

/// Why a check for updates failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// A repository owner or name was not valid.
    #[error("the repository name is not valid")]
    InvalidRepository,
    /// The current or release version could not be compared.
    #[error("the version `{version}` is not a valid semantic version")]
    InvalidVersion {
        /// Text that failed to parse.
        version: String,
    },
    /// Network access is disabled.
    #[error("network access is disabled")]
    NotAllowed,
    /// The server could not be reached.
    #[error("the server could not be reached")]
    Offline,
    /// The request timed out.
    #[error("the request timed out")]
    TimedOut,
    /// The response was larger than allowed.
    #[error("the response is too large")]
    TooLarge,
    /// The server asked the client to slow down.
    #[error("the server rate limited the request")]
    RateLimited {
        /// Delay requested by the server, when it sent one.
        retry_after: Option<Duration>,
    },
    /// The server answered with an unexpected status.
    #[error("unexpected HTTP status {status}")]
    Status {
        /// HTTP status code.
        status: u16,
    },
    /// The request was cancelled.
    #[error("the request was cancelled")]
    Cancelled,
    /// The request or its response could not be understood.
    #[error("the request or response was malformed")]
    Malformed,
    /// The releases response was not a valid JSON list.
    #[error("invalid release response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
}
