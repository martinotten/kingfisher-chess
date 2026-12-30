//! Failure of an HTTP request.

use std::time::Duration;

/// Why a request failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    /// Network access is disabled.
    #[error("network access is disabled")]
    NotAllowed,
    /// The server could not be reached.
    #[error("the server could not be reached")]
    Offline,
    /// The request timed out.
    #[error("the request timed out")]
    TimedOut,
    /// The server asked the client to slow down.
    #[error("the server rate limited the request")]
    RateLimited {
        /// Delay requested by the server, when it sent one.
        retry_after: Option<Duration>,
    },
    /// The server answered with a non-success status.
    #[error("unexpected HTTP status {0}")]
    Status(u16),
    /// The response was larger than the allowed limit.
    #[error("the response is too large")]
    TooLarge,
    /// The request was cancelled.
    #[error("the request was cancelled")]
    Cancelled,
    /// The request or redirect could not be understood.
    #[error("the request or response could not be understood")]
    Malformed,
}
