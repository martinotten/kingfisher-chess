//! Failure of a tablebase probe.

use crate::allow_network::RequestError;

/// Why a tablebase probe failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TablebaseError {
    /// The position has too many pieces or castling rights.
    #[error("the tablebase does not cover this position")]
    NotCovered,
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The response was not a valid tablebase document.
    #[error("invalid tablebase response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
}
