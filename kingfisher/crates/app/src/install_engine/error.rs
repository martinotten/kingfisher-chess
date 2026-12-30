//! Failure of an engine catalogue or archive operation.

use std::time::Duration;

use super::verify::Checksum;

/// Why an engine catalogue operation failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// The operating system name is empty or contains unsupported characters.
    #[error("the operating system is not valid")]
    InvalidTarget,
    /// The archive download URL is not a valid HTTPS URL.
    #[error("the archive download URL is not valid")]
    InvalidDownloadUrl,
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
    /// The catalogue or archive response could not be parsed.
    #[error("invalid engine response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
    /// The downloaded archive did not match the catalogue checksum.
    #[error("archive checksum {actual} does not match expected {expected}")]
    ChecksumMismatch {
        /// Checksum listed in the catalogue.
        expected: Checksum,
        /// Checksum computed from the downloaded bytes.
        actual: Checksum,
    },
    /// The archive chunk could not be written to the sink.
    #[error("the archive could not be written")]
    Storage,
}
