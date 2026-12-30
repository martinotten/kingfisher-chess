//! Failure of an opening explorer request.

use std::fmt;
use std::time::Duration;

/// Which explorer endpoint produced a response or error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// Public Lichess games.
    Lichess,
    /// Lichess games of one player.
    Player,
    /// Master games.
    Masters,
}

impl Endpoint {
    /// Returns the path segment of the endpoint.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lichess => "lichess",
            Self::Player => "player",
            Self::Masters => "masters",
        }
    }

    /// Returns the user-facing name of the endpoint.
    pub fn label(self) -> &'static str {
        match self {
            Self::Lichess | Self::Player => "Lichess games",
            Self::Masters => "master games",
        }
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Why an explorer request failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExplorerError {
    /// A filter value was not valid.
    #[error("the {field} filter is not valid")]
    InvalidOptions {
        /// Name of the rejected filter.
        field: &'static str,
    },
    /// Network access is disabled.
    #[error("failed to fetch {endpoint}: network access is disabled")]
    NotAllowed {
        /// Endpoint that was requested.
        endpoint: Endpoint,
    },
    /// The server could not be reached.
    #[error("failed to fetch {endpoint}: the server could not be reached")]
    Offline {
        /// Endpoint that was requested.
        endpoint: Endpoint,
    },
    /// The request timed out.
    #[error("failed to fetch {endpoint}: the request timed out")]
    TimedOut {
        /// Endpoint that was requested.
        endpoint: Endpoint,
    },
    /// The response was larger than allowed.
    #[error("failed to fetch {endpoint}: the response is too large")]
    TooLarge {
        /// Endpoint that was requested.
        endpoint: Endpoint,
    },
    /// The server asked the client to slow down.
    #[error("failed to fetch {endpoint}: rate limited")]
    RateLimited {
        /// Endpoint that was requested.
        endpoint: Endpoint,
        /// Delay requested by the server, when it sent one.
        retry_after: Option<Duration>,
    },
    /// The server requires a token or rejected the supplied one.
    #[error("failed to fetch {endpoint}: a valid Lichess token is required")]
    Unauthorized {
        /// Endpoint that was requested.
        endpoint: Endpoint,
    },
    /// The server answered with an unexpected status.
    #[error("failed to fetch {endpoint}: unexpected HTTP status {status}")]
    Status {
        /// Endpoint that was requested.
        endpoint: Endpoint,
        /// HTTP status code.
        status: u16,
    },
    /// The request was cancelled.
    #[error("the request was cancelled")]
    Cancelled,
    /// The request or its response could not be understood.
    #[error("failed to fetch {endpoint}: the response was malformed")]
    Malformed {
        /// Endpoint that was requested.
        endpoint: Endpoint,
    },
    /// The response was not a valid explorer document.
    #[error("failed to fetch {endpoint}: invalid response: {message}")]
    InvalidResponse {
        /// Endpoint that was requested.
        endpoint: Endpoint,
        /// Description of the parse failure.
        message: String,
    },
}
