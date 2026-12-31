//! Values the setup view draws for one editing session.

use kingfisher_domain::set_up_position::{FenProblem, PositionProblem, SetupPosition};
use shakmaty::{CastlingSide, Color, Piece, Square};

/// Which kind of game the setup session prepares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupMode {
    /// A new unsaved game started from the chosen position.
    NewGame,
    /// The shown position of an open game is being edited in place.
    EditGame {
        /// Whether the game contains moves that applying would remove.
        has_moves: bool,
    },
}

impl SetupMode {
    /// Whether this session edits an open game.
    pub const fn is_edit(self) -> bool {
        matches!(self, Self::EditGame { .. })
    }
}

/// A problem that blocks applying the current position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupIssue {
    /// The halfmove clock text is not a whole number.
    InvalidHalfmove,
    /// The fullmove number text is not a whole number of at least 1.
    InvalidFullmove,
    /// The position cannot arise in a legal game.
    Position(PositionProblem),
}

/// Why the FEN field could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FenError {
    /// The text is not a valid FEN.
    Syntax(FenProblem),
    /// The FEN describes an illegal position.
    Illegal(Vec<PositionProblem>),
}

/// One of the four castling rights as the editor offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastlingSlot {
    /// Which side castles.
    pub color: Color,
    /// King or queen side.
    pub side: CastlingSide,
    /// Rook square that would carry the right, if king and rook stand there.
    pub rook: Option<Square>,
    /// Whether the right is currently enabled.
    pub enabled: bool,
}

/// Everything the setup view shows for one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupSnapshot {
    /// New game or edit of an open game.
    pub mode: SetupMode,
    /// Current editable position, possibly illegal.
    pub position: SetupPosition,
    /// Canonical FEN of the position.
    pub fen: String,
    /// Text the FEN field shows or keeps after an error.
    pub fen_text: String,
    /// Why the FEN text could not be loaded, if it failed.
    pub fen_error: Option<FenError>,
    /// Halfmove clock draft.
    pub halfmove_text: String,
    /// Fullmove number draft.
    pub fullmove_text: String,
    /// Selected palette piece, or eraser when `None`.
    pub brush: Option<Piece>,
    /// Whether the board is shown from Black's side.
    pub flipped: bool,
    /// All four castling slots in White king, White queen, Black king,
    /// Black queen order.
    pub castling: [CastlingSlot; 4],
    /// Current en passant target.
    pub ep_square: Option<Square>,
    /// Selectable en passant values, starting with none.
    pub ep_options: Vec<Option<Square>>,
    /// Problems that currently block applying.
    pub issues: Vec<SetupIssue>,
    /// Whether the Apply button is enabled.
    pub can_apply: bool,
    /// Whether the one-time loss question is open.
    pub confirm_apply: bool,
}
