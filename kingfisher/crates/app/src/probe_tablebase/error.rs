//! Failure of a tablebase probe.

use crate::allow_network::RequestError;

/// Why a tablebase probe failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TablebaseError {
    /// The position has more pieces than the tablebase covers.
    #[error("the position has {pieces} pieces; the tablebase covers at most 7")]
    NotProbeable {
        /// Number of pieces on the board.
        pieces: usize,
    },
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
