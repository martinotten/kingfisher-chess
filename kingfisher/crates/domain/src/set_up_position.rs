//! A position being built by hand, which need not be legal yet.
//!
//! The board, side to move, castling rights, en passant square and move
//! counters are edited independently. Formatting and parsing FEN keeps the
//! editable state in both directions, while validation names the precise
//! reason a position cannot become a game start.

mod edit_board;
mod error;
mod find_moves;
mod read_position;

pub use error::{FenProblem, PositionProblem, SetupError};

use shakmaty::fen::Fen;
use shakmaty::{Bitboard, Board, CastlingMode, CastlingSide, Color, Piece, Setup, Square};

/// An editable chess position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupPosition {
    pub(super) board: Board,
    pub(super) turn: Color,
    pub(super) castling_rights: Bitboard,
    pub(super) castling_mode: CastlingMode,
    pub(super) ep_square: Option<Square>,
    pub(super) halfmoves: u32,
    pub(super) fullmoves: u32,
}

impl Default for SetupPosition {
    fn default() -> Self {
        Self::new()
    }
}

impl SetupPosition {
    /// The ordinary initial chess position.
    pub fn new() -> Self {
        Self::from_setup(Setup::initial(), CastlingMode::Standard)
    }

    /// An empty board with default counters and no rights.
    pub fn empty() -> Self {
        Self::from_setup(Setup::empty(), CastlingMode::Standard)
    }

    /// Builds an editable position from a shakmaty setup.
    pub fn from_setup(setup: Setup, castling_mode: CastlingMode) -> Self {
        Self {
            board: setup.board,
            turn: setup.turn,
            castling_rights: setup.castling_rights,
            castling_mode,
            ep_square: setup.ep_square,
            halfmoves: setup.halfmoves,
            fullmoves: setup.fullmoves.get(),
        }
    }

    /// The board in its current, possibly illegal, state.
    pub const fn board(&self) -> &Board {
        &self.board
    }

    /// The piece on `square`, if any.
    pub fn piece_at(&self, square: Square) -> Option<Piece> {
        self.board.piece_at(square)
    }

    /// Side to move.
    pub const fn turn(&self) -> Color {
        self.turn
    }

    /// Squares carrying castling rights, as rook positions.
    pub const fn castling_rights(&self) -> Bitboard {
        self.castling_rights
    }

    /// The castling rules kept for this position.
    pub const fn castling_mode(&self) -> CastlingMode {
        self.castling_mode
    }

    /// The en passant target square.
    pub const fn ep_square(&self) -> Option<Square> {
        self.ep_square
    }

    /// Halfmove clock.
    pub const fn halfmoves(&self) -> u32 {
        self.halfmoves
    }

    /// Fullmove number.
    pub const fn fullmoves(&self) -> u32 {
        self.fullmoves
    }

    /// The rook square that could carry a castling right for `color` and
    /// `side`, if king and rook stand on their backrank.
    pub fn castling_rook(&self, color: Color, side: CastlingSide) -> Option<Square> {
        let king = self.board.king_of(color)?;
        if king.rank() != color.backrank() {
            return None;
        }
        let rook = Piece {
            color,
            role: shakmaty::Role::Rook,
        };
        let candidates = (self.board.by_piece(rook) & color.backrank()).into_iter();
        match side {
            CastlingSide::QueenSide => candidates.filter(|square| *square < king).min(),
            CastlingSide::KingSide => candidates.filter(|square| *square > king).max(),
        }
    }

    /// Whether the right for `color` and `side` is currently enabled.
    pub fn has_castling_right(&self, color: Color, side: CastlingSide) -> bool {
        self.castling_rook(color, side)
            .is_some_and(|rook| self.castling_rights.contains(rook))
    }

    pub(super) fn to_setup(&self) -> Setup {
        let fullmoves =
            std::num::NonZeroU32::new(self.fullmoves).unwrap_or(std::num::NonZeroU32::MIN);
        Setup {
            board: self.board.clone(),
            promoted: Bitboard::EMPTY,
            pockets: None,
            turn: self.turn,
            castling_rights: self.castling_rights,
            ep_square: self.ep_square,
            remaining_checks: None,
            halfmoves: self.halfmoves,
            fullmoves,
        }
    }

    pub(super) fn to_fen(&self) -> String {
        let mut fen = match Fen::try_from_setup(self.to_setup()) {
            Ok(fen) => fen.to_string(),
            Err(error) => error.ignore().to_string(),
        };
        if self.fullmoves == 0
            && let Some((head, _)) = fen.rsplit_once(' ')
        {
            fen = format!("{head} 0");
        }
        fen
    }
}

#[cfg(test)]
mod tests;
