//! Failure of an account operation.

use std::time::Duration;

/// Why an account operation failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    /// An account name is empty or contains unsupported characters.
    #[error("the account name is not valid")]
    InvalidUsername,
    /// An access token is empty.
    #[error("the access token is empty")]
    InvalidToken,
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
    /// The request or response could not be understood.
    #[error("the request or response was malformed")]
    Malformed,
    /// The response was not a valid account document.
    #[error("invalid account response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
    /// The OAuth callback could not be bound or read.
    #[error("the sign-in callback is unavailable")]
    CallbackUnavailable,
    /// The OAuth callback carried a different state value.
    #[error("the sign-in response did not match this sign-in attempt")]
    OAuthStateMismatch,
    /// A game chunk could not be written to the sink.
    #[error("the game file could not be written")]
    Storage,
}
