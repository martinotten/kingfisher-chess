//! Failure of a tablebase probe.

use std::time::Duration;

/// Why a tablebase probe failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TablebaseError {
    /// The text was not a valid chess position.
    #[error("the position is not a valid FEN")]
    InvalidFen,
    /// The position has more pieces than the tablebase covers.
    #[error("the position has {pieces} pieces; the tablebase covers at most 7")]
    NotProbeable {
        /// Number of pieces on the board.
        pieces: usize,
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
    /// The response was not a valid tablebase document.
    #[error("invalid tablebase response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
}
