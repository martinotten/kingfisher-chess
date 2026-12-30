//! Failures while encoding or decoding a stored game.

/// Why a game could not be converted between PGN and its stored row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The stored row is damaged or does not match its tags.
    #[error("the stored game is damaged")]
    Damaged,
    /// A move byte does not name a legal move of its position.
    #[error("a stored move is not legal in its position")]
    InvalidMove,
}
