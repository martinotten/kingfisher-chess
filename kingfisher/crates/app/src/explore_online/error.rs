//! Failure of an opening explorer request.

use crate::allow_network::RequestError;

/// The part of the filter that cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterField {
    /// The player name has characters that no Lichess name has.
    Player,
    /// A year is out of range or the first one lies after the last one.
    Years,
}

/// Why an explorer request failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExplorerError {
    /// A filter value was not valid.
    #[error("the {0:?} filter is not valid")]
    InvalidFilter(FilterField),
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The answer was not understood.
    #[error("invalid explorer response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
}

impl ExplorerError {
    /// Whether signing in to Lichess again would help.
    pub fn needs_sign_in(&self) -> bool {
        matches!(self, Self::Request(RequestError::Status(401)))
    }
}
