//! Typed board conditions and step rules.

use shakmaty::{Chess, Color, Move, Piece, Role, Square};

/// How the steps of a condition relate to one another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepRelation {
    /// All steps hold at the same ply.
    #[default]
    Together,
    /// One step holds after another at strictly later plies, not necessarily adjacent.
    InOrder,
    /// The steps hold without a gap on adjacent plies.
    Consecutive,
}

/// One grouping of rules that must all hold together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Rules combined with "and" at this step.
    pub rules: Vec<BoardRule>,
}

/// A board condition narrowing the game list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardCondition {
    /// An exact chess position, compared by board, turn, castling and en passant.
    Exact(Chess),
    /// Required pieces and empty squares at one position.
    Pieces(PiecesCondition),
    /// Rules grouped into steps with a relation between the steps.
    Steps {
        /// How steps relate to one another.
        relation: StepRelation,
        /// The ordered steps.
        steps: Vec<Step>,
    },
}

/// Piece counts excluding kings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PieceCounts {
    /// Queens.
    pub queens: u8,
    /// Rooks.
    pub rooks: u8,
    /// Bishops.
    pub bishops: u8,
    /// Knights.
    pub knights: u8,
    /// Pawns.
    pub pawns: u8,
}

/// Exact material for both sides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Material {
    /// White piece counts.
    pub white: PieceCounts,
    /// Black piece counts.
    pub black: PieceCounts,
}

/// Exact white-minus-black piece counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaterialDifference {
    /// White minus black queens.
    pub queens: i8,
    /// White minus black rooks.
    pub rooks: i8,
    /// White minus black bishops.
    pub bishops: i8,
    /// White minus black knights.
    pub knights: i8,
    /// White minus black pawns.
    pub pawns: i8,
}

/// One square and the piece expected there; `None` means any piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PieceOnSquare {
    /// Square to inspect.
    pub square: Square,
    /// Required piece, or any piece when `None`.
    pub piece: Option<Piece>,
}

/// Squares that must be occupied and squares that must be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PiecesCondition {
    /// Required occupied squares.
    pub occupied: Vec<PieceOnSquare>,
    /// Squares that must be empty.
    pub empty: Vec<Square>,
}

/// A typed move token for the "move played" rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayedMove {
    /// Exact chess move.
    Move(Move),
    /// A null move.
    Null,
}

/// A pattern for a moved piece; `None` matches any colour or role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PiecePattern {
    /// Required piece colour, or any colour.
    pub color: Option<Color>,
    /// Required piece role, or any role.
    pub role: Option<Role>,
}

/// What the next move captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturedPiece {
    /// A quiet move captured nothing.
    Quiet,
    /// Any capture.
    Any,
    /// A capture of this role.
    Role(Role),
}

/// One rule evaluated at a position and its next move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardRule {
    /// Exact material counts for both sides.
    Material(Material),
    /// Exact white-minus-black counts.
    MaterialDifference(MaterialDifference),
    /// Piece placement and empty squares.
    Pieces(PiecesCondition),
    /// The next move is this exact move.
    MovePlayed(PlayedMove),
    /// The next move moves a matching piece.
    PieceMoved(PiecePattern),
    /// The next move captures the matching kind of piece.
    PieceCaptured(CapturedPiece),
    /// Side to move at this position.
    SideToMove(Color),
}
