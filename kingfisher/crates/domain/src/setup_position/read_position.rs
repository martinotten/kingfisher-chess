//! Reading, formatting and validating setup positions.

use std::str::FromStr;

use shakmaty::fen::{Fen, ParseFenError};
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

use crate::game_tree::StartPosition;

use super::error::{PositionProblem, SetupError, map_problems};
use super::{FenProblem, SetupPosition};

impl SetupPosition {
    /// Parses a FEN into an editable state without requiring legality.
    ///
    /// # Errors
    ///
    /// Returns the malformed FEN field as a [`FenProblem`].
    pub fn from_fen(fen: &str) -> Result<Self, FenProblem> {
        let trimmed = fen.trim();
        if trimmed.is_empty() {
            return Err(FenProblem::InvalidFen);
        }
        if trimmed.split_whitespace().nth(5) == Some("0") {
            return Err(FenProblem::InvalidFullmoves);
        }
        let parsed = Fen::from_str(trimmed).map_err(|error| map_fen_error(&error))?;
        let mode = CastlingMode::detect(parsed.as_setup());
        Ok(Self::from_setup(parsed.into_setup(), mode))
    }

    /// Builds the editable state of a position currently shown in a game.
    pub fn from_position(position: &Chess) -> Self {
        let setup = position.to_setup(EnPassantMode::Legal);
        Self::from_setup(setup, position.castles().mode())
    }

    /// Formats the editable state as a FEN.
    pub fn fen(&self) -> String {
        self.to_fen()
    }

    /// Every reason the position cannot be played, in a stable order.
    pub fn problems(&self) -> Vec<PositionProblem> {
        let setup = self.to_setup();
        match setup.position::<Chess>(self.castling_mode) {
            Ok(_) => Vec::new(),
            Err(error) => map_problems(error.kinds()),
        }
    }

    /// Validates the position and builds a game start.
    ///
    /// # Errors
    ///
    /// Returns the fullmove, illegal position or FEN problem that blocks it.
    pub fn validate(&self) -> Result<StartPosition, SetupError> {
        if self.fullmoves == 0 {
            return Err(SetupError::InvalidFullmove);
        }
        let problems = self.problems();
        if !problems.is_empty() {
            return Err(SetupError::IllegalPosition(problems));
        }
        StartPosition::from_fen_with_mode(&self.fen(), self.castling_mode)
            .map_err(|_| SetupError::Fen(FenProblem::InvalidFen))
    }

    /// Builds the editable state of an opening suggestion.
    pub fn from_opening(setup: shakmaty::Setup) -> Self {
        let mode = CastlingMode::detect(&setup);
        Self::from_setup(setup, mode)
    }
}

fn map_fen_error(error: &ParseFenError) -> FenProblem {
    match error {
        ParseFenError::InvalidFen => FenProblem::InvalidFen,
        ParseFenError::InvalidBoard => FenProblem::InvalidBoard,
        ParseFenError::InvalidPocket => FenProblem::InvalidPocket,
        ParseFenError::InvalidTurn => FenProblem::InvalidTurn,
        ParseFenError::InvalidCastling => FenProblem::InvalidCastling,
        ParseFenError::InvalidEpSquare => FenProblem::InvalidEnPassantSquare,
        ParseFenError::InvalidHalfmoveClock => FenProblem::InvalidHalfmoveClock,
        ParseFenError::InvalidFullmoves => FenProblem::InvalidFullmoves,
        ParseFenError::InvalidRemainingChecks => FenProblem::InvalidFen,
    }
}
