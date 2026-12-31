//! Commands, results and side effects of a setup editing session.

use kingfisher_domain::game_tree::StartPosition;
use kingfisher_domain::name_opening::OpeningSuggestion;
use shakmaty::{CastlingSide, Color, Piece, Square};

/// One change requested from the setup flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupAction {
    /// Select the palette piece, or the eraser with `None`.
    SelectBrush(Option<Piece>),
    /// Place a piece on a square.
    PlacePiece {
        /// Target square.
        square: Square,
        /// Piece to place.
        piece: Piece,
    },
    /// Remove the piece on a square.
    RemovePiece(Square),
    /// Move a piece, or remove it when `to` is `None`.
    MovePiece {
        /// Source square.
        from: Square,
        /// Destination square, or outside the board.
        to: Option<Square>,
    },
    /// Empty the board and reset side, rights, en passant and clocks.
    Clear,
    /// Restore the standard starting position.
    ResetStart,
    /// Flip the board orientation.
    Flip,
    /// Choose the side to move.
    SetTurn(Color),
    /// Toggle a castling right when king and rook allow it.
    ToggleCastling {
        /// Side whose right changes.
        color: Color,
        /// King or queen side.
        side: CastlingSide,
    },
    /// Choose a possible en passant square, or none.
    SetEnPassant(Option<Square>),
    /// Change the halfmove clock draft.
    SetHalfmove(String),
    /// Change the fullmove number draft.
    SetFullmove(String),
    /// Change the FEN field text.
    SetFen(String),
    /// Load an opening position.
    UseOpening(OpeningSuggestion),
    /// Apply the position, asking once when a game with moves would lose them.
    Apply,
    /// Confirm the pending loss question.
    ConfirmApply,
    /// Keep editing after the loss question.
    DismissConfirm,
    /// Leave setup without changing anything.
    Cancel,
}

/// A validated position ready to become a game start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedSetup {
    /// Validated game start, including Chess960 castling mode.
    pub start: StartPosition,
    /// Whether the board was flipped in the editor.
    pub flipped: bool,
}

/// Work the composer must carry out after applying an action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupEffects {
    /// The position to apply, when the user confirmed or no question was needed.
    pub applied: Option<AppliedSetup>,
    /// The user cancelled the setup.
    pub cancelled: bool,
}
