//! Typed reasons a setup position cannot be parsed or played.

use shakmaty::PositionErrorKinds;

/// A syntactically malformed FEN field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenProblem {
    /// The text is not a FEN at all.
    InvalidFen,
    /// The piece placement is malformed.
    InvalidBoard,
    /// A pocket appeared in a standard FEN.
    InvalidPocket,
    /// The side to move is neither `w` nor `b`.
    InvalidTurn,
    /// The castling field is malformed.
    InvalidCastling,
    /// The en passant field is not a square or `-`.
    InvalidEnPassantSquare,
    /// The halfmove clock is not a number.
    InvalidHalfmoveClock,
    /// The fullmove number is not a number.
    InvalidFullmoves,
}

/// A reason shakmaty rejects the position as unplayable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionProblem {
    /// The board has no pieces.
    EmptyBoard,
    /// A king is missing.
    MissingKing,
    /// A side has more than one king.
    TooManyKings,
    /// A pawn stands on the first or last rank.
    PawnsOnBackrank,
    /// Castling rights do not fit the kings and rooks.
    InvalidCastlingRights,
    /// The en passant square is impossible here.
    InvalidEnPassantSquare,
    /// The side not to move is in check.
    OppositeCheckInCheck,
    /// The checks cannot arise from a legal move.
    ImpossibleCheck,
    /// More material than a legal game can hold.
    TooMuchMaterial,
    /// A variant rule is violated.
    Variant,
}

/// Why a position cannot become a game start.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    /// The FEN text is malformed.
    #[error("invalid FEN: {0:?}")]
    Fen(FenProblem),
    /// The position is not a legal chess position.
    #[error("illegal position: {0:?}")]
    IllegalPosition(Vec<PositionProblem>),
    /// The fullmove number is zero.
    #[error("the fullmove number must be at least 1")]
    InvalidFullmove,
}

pub(super) fn map_problems(kinds: PositionErrorKinds) -> Vec<PositionProblem> {
    let mut problems = Vec::new();
    for (flag, problem) in [
        (PositionErrorKinds::EMPTY_BOARD, PositionProblem::EmptyBoard),
        (
            PositionErrorKinds::MISSING_KING,
            PositionProblem::MissingKing,
        ),
        (
            PositionErrorKinds::TOO_MANY_KINGS,
            PositionProblem::TooManyKings,
        ),
        (
            PositionErrorKinds::PAWNS_ON_BACKRANK,
            PositionProblem::PawnsOnBackrank,
        ),
        (
            PositionErrorKinds::INVALID_CASTLING_RIGHTS,
            PositionProblem::InvalidCastlingRights,
        ),
        (
            PositionErrorKinds::INVALID_EP_SQUARE,
            PositionProblem::InvalidEnPassantSquare,
        ),
        (
            PositionErrorKinds::OPPOSITE_CHECK,
            PositionProblem::OppositeCheckInCheck,
        ),
        (
            PositionErrorKinds::IMPOSSIBLE_CHECK,
            PositionProblem::ImpossibleCheck,
        ),
        (
            PositionErrorKinds::TOO_MUCH_MATERIAL,
            PositionProblem::TooMuchMaterial,
        ),
        (PositionErrorKinds::VARIANT, PositionProblem::Variant),
    ] {
        if kinds.contains(flag) {
            problems.push(problem);
        }
    }
    problems
}
