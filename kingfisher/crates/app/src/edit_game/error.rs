//! Failures while editing a game tree or its starting position.

use kingfisher_domain::edit_tree::EditError;

/// A syntactic part of a FEN that could not be parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenProblem {
    /// The text is not a FEN at all.
    InvalidFen,
    /// The piece placement part is malformed.
    InvalidBoard,
    /// A pocket part appeared in a standard chess FEN.
    InvalidPocket,
    /// The side-to-move part is not `w` or `b`.
    InvalidTurn,
    /// The castling part is malformed.
    InvalidCastling,
    /// The en passant part is not a valid square or `-`.
    InvalidEnPassantSquare,
    /// Remaining checks only exist in variants.
    InvalidRemainingChecks,
    /// The halfmove clock is not a number.
    InvalidHalfmoveClock,
    /// The fullmove number is not a number.
    InvalidFullmoves,
}

/// A reason shakmaty rejects a setup board as an illegal position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionProblem {
    /// The board has no pieces.
    EmptyBoard,
    /// A king is missing.
    MissingKing,
    /// A player has more than one king.
    TooManyKings,
    /// A pawn stands on the first or last rank.
    PawnsOnBackrank,
    /// Castling rights do not fit the standard castling mode.
    InvalidCastlingRights,
    /// The en passant square is impossible for the board.
    InvalidEnPassantSquare,
    /// The player who is not to move is in check.
    OppositeCheckInCheck,
    /// The check configuration cannot arise from a legal move.
    ImpossibleCheck,
    /// There is more material than can be reached legally.
    TooMuchMaterial,
    /// A variant-specific rule is violated.
    Variant,
}

/// Why an edit or a start position was refused.
#[derive(Debug, thiserror::Error)]
pub enum EditGameError {
    /// The game tree refused the edit.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// A FEN field was malformed.
    #[error("invalid FEN field: {0:?}")]
    FenProblem(FenProblem),
    /// The setup board is not a legal chess position.
    #[error("illegal position: {0:?}")]
    IllegalPosition(Vec<PositionProblem>),
    /// The fullmove number must be at least one.
    #[error("the fullmove number must be at least 1")]
    InvalidFullmove,
}
