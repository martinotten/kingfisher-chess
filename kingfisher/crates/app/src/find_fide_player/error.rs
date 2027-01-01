//! Failure of a search in the rating list.

use crate::allow_network::RequestError;

/// Why the rating list gave no answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FideError {
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The answer was not a list of players.
    #[error("invalid answer of the rating list: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
}
