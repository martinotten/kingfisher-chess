//! Failure of an opening explorer request.

use std::fmt;

use crate::allow_network::RequestError;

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
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The response was not a valid explorer document.
    #[error("failed to fetch {endpoint}: invalid response: {message}")]
    InvalidResponse {
        /// Endpoint that was requested.
        endpoint: Endpoint,
        /// Description of the parse failure.
        message: String,
    },
}
