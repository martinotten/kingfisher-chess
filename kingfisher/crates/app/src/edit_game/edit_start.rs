//! Editing the starting position of a game on a setup board.

use std::num::NonZeroU32;
use std::str::FromStr;

use kingfisher_domain::game_tree::StartPosition;
use shakmaty::fen::{Fen, ParseFenError};
use shakmaty::{
    Bitboard, Board, CastlingMode, Chess, Color, Piece, PositionErrorKinds, Setup, Square,
};

use super::error::{EditGameError, FenProblem, PositionProblem};

/// The editable starting position of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardSetup {
    board: Board,
    turn: Color,
    castling_rights: Bitboard,
    ep_square: Option<Square>,
    halfmoves: u32,
    fullmoves: u32,
}

impl BoardSetup {
    /// The ordinary initial chess position.
    pub fn new() -> Self {
        Self::from_setup(Setup::initial())
    }

    /// An empty board with default clocks and no rights.
    pub fn empty() -> Self {
        Self::from_setup(Setup::empty())
    }

    /// Parses a setup board from a FEN.
    ///
    /// # Errors
    ///
    /// Returns [`EditGameError::FenProblem`] naming the malformed FEN part.
    pub fn from_fen(fen: &str) -> Result<Self, EditGameError> {
        let parsed = Fen::from_str(fen.trim()).map_err(|error| map_fen_error(&error))?;
        Ok(Self::from_setup(parsed.into_setup()))
    }

    /// The setup board of an existing game start.
    ///
    /// # Errors
    ///
    /// Returns [`EditGameError::FenProblem`] if the stored FEN cannot be read.
    pub fn from_start(start: &StartPosition) -> Result<Self, EditGameError> {
        Self::from_fen(start.fen())
    }

    fn from_setup(setup: Setup) -> Self {
        Self {
            board: setup.board,
            turn: setup.turn,
            castling_rights: setup.castling_rights,
            ep_square: setup.ep_square,
            halfmoves: setup.halfmoves,
            fullmoves: setup.fullmoves.get(),
        }
    }

    fn to_setup(&self) -> Result<Setup, EditGameError> {
        let fullmoves = NonZeroU32::new(self.fullmoves).ok_or(EditGameError::InvalidFullmove)?;
        Ok(Setup {
            board: self.board.clone(),
            promoted: Bitboard::EMPTY,
            pockets: None,
            turn: self.turn,
            castling_rights: self.castling_rights,
            ep_square: self.ep_square,
            remaining_checks: None,
            halfmoves: self.halfmoves,
            fullmoves,
        })
    }

    /// The piece on `square`.
    pub fn piece_at(&self, square: Square) -> Option<Piece> {
        self.board.piece_at(square)
    }

    /// Places or removes a piece.
    pub fn set_piece(&mut self, square: Square, piece: Option<Piece>) {
        match piece {
            Some(piece) => self.board.set_piece_at(square, piece),
            None => {
                self.board.discard_piece_at(square);
            }
        }
    }

    /// Empties the board and resets side, rights, en passant and clocks.
    pub fn clear(&mut self) {
        *self = Self::empty();
    }

    /// Side to move.
    pub const fn turn(&self) -> Color {
        self.turn
    }

    /// Sets the side to move.
    pub fn set_turn(&mut self, turn: Color) {
        self.turn = turn;
    }

    /// Squares with castling rook rights.
    pub const fn castling_rights(&self) -> Bitboard {
        self.castling_rights
    }

    /// Replaces the castling rights.
    pub fn set_castling_rights(&mut self, rights: Bitboard) {
        self.castling_rights = rights;
    }

    /// The en passant target square.
    pub const fn ep_square(&self) -> Option<Square> {
        self.ep_square
    }

    /// Sets the en passant target square.
    pub fn set_ep_square(&mut self, square: Option<Square>) {
        self.ep_square = square;
    }

    /// Halfmove clock shown in the FEN.
    pub const fn halfmoves(&self) -> u32 {
        self.halfmoves
    }

    /// Sets the halfmove clock.
    pub fn set_halfmoves(&mut self, halfmoves: u32) {
        self.halfmoves = halfmoves;
    }

    /// Fullmove number shown in the FEN.
    pub const fn fullmoves(&self) -> u32 {
        self.fullmoves
    }

    /// Sets the fullmove number; zero is refused when validating.
    pub fn set_fullmoves(&mut self, fullmoves: u32) {
        self.fullmoves = fullmoves;
    }

    /// Formats the setup as a FEN.
    pub fn fen(&self) -> String {
        let fullmoves = NonZeroU32::new(self.fullmoves).unwrap_or(NonZeroU32::MIN);
        let setup = Setup {
            board: self.board.clone(),
            promoted: Bitboard::EMPTY,
            pockets: None,
            turn: self.turn,
            castling_rights: self.castling_rights,
            ep_square: self.ep_square,
            remaining_checks: None,
            halfmoves: self.halfmoves,
            fullmoves,
        };
        let mut fen = match Fen::try_from_setup(setup) {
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

    /// Validates the setup with shakmaty and builds a game start.
    ///
    /// # Errors
    ///
    /// Returns [`EditGameError::InvalidFullmove`] for zero and
    /// [`EditGameError::IllegalPosition`] with shakmaty's reasons when the
    /// position cannot be played.
    pub fn validate(&self) -> Result<StartPosition, EditGameError> {
        let setup = self.to_setup()?;
        setup
            .position::<Chess>(CastlingMode::Standard)
            .map_err(|error| EditGameError::IllegalPosition(map_problems(error.kinds())))?;
        StartPosition::from_fen(&self.fen())
            .map_err(|_| EditGameError::FenProblem(FenProblem::InvalidFen))
    }
}

impl Default for BoardSetup {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn map_fen_error(error: &ParseFenError) -> EditGameError {
    let problem = match *error {
        ParseFenError::InvalidFen => FenProblem::InvalidFen,
        ParseFenError::InvalidBoard => FenProblem::InvalidBoard,
        ParseFenError::InvalidPocket => FenProblem::InvalidPocket,
        ParseFenError::InvalidTurn => FenProblem::InvalidTurn,
        ParseFenError::InvalidCastling => FenProblem::InvalidCastling,
        ParseFenError::InvalidEpSquare => FenProblem::InvalidEnPassantSquare,
        ParseFenError::InvalidRemainingChecks => FenProblem::InvalidRemainingChecks,
        ParseFenError::InvalidHalfmoveClock => FenProblem::InvalidHalfmoveClock,
        ParseFenError::InvalidFullmoves => FenProblem::InvalidFullmoves,
    };
    EditGameError::FenProblem(problem)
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
