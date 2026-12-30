//! Parses and validates a Lichess puzzle FEN and UCI move list.

use std::str::FromStr;

use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Move, Position};

use super::parse_move::parse_move_pair;

/// Why a puzzle line cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PuzzleLineError {
    /// The FEN does not describe a playable chess position.
    #[error("the puzzle FEN is invalid")]
    InvalidFen,
    /// A move in the line is not legal in its position.
    #[error("a puzzle move is illegal")]
    IllegalMove,
    /// The line has fewer than the opponent move and one solver move.
    #[error("the puzzle has too few moves")]
    TooFewMoves,
}

/// A validated puzzle line with the position after every ply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleLine {
    start: Chess,
    positions: Vec<Chess>,
    moves: Vec<Move>,
    ucis: Vec<String>,
}

impl PuzzleLine {
    /// Parses a FEN and a whitespace-separated list of UCI moves.
    ///
    /// # Errors
    ///
    /// Returns the first problem: an invalid FEN, too few moves or an illegal
    /// move in its position.
    pub fn parse(fen: &str, moves: &str) -> Result<Self, PuzzleLineError> {
        let start = parse_start(fen)?;
        let tokens: Vec<&str> = moves.split_whitespace().collect();
        if tokens.len() < 2 {
            return Err(PuzzleLineError::TooFewMoves);
        }
        let mut positions = Vec::with_capacity(tokens.len().saturating_add(1));
        positions.push(start.clone());
        let mut parsed_moves = Vec::with_capacity(tokens.len());
        let mut ucis = Vec::with_capacity(tokens.len());
        for token in tokens {
            let Some(position) = positions.last() else {
                return Err(PuzzleLineError::InvalidFen);
            };
            let mv = parse_move_pair(position, token)?;
            let Some(next) = position.clone().play(mv).ok() else {
                return Err(PuzzleLineError::IllegalMove);
            };
            parsed_moves.push(mv);
            ucis.push(token.to_ascii_lowercase());
            positions.push(next);
        }
        Ok(Self {
            start,
            positions,
            moves: parsed_moves,
            ucis,
        })
    }

    /// Validates a puzzle line without keeping it.
    ///
    /// # Errors
    ///
    /// Returns the first problem found by [`Self::parse`].
    pub fn validate(fen: &str, moves: &str) -> Result<(), PuzzleLineError> {
        Self::parse(fen, moves).map(|_| ())
    }

    /// The position before the opponent's first move.
    pub fn start_position(&self) -> &Chess {
        &self.start
    }

    /// The position after playing `plies` moves from the start.
    pub fn position_after(&self, plies: usize) -> Option<&Chess> {
        self.positions.get(plies)
    }

    /// Number of moves in the full solution line.
    pub fn len(&self) -> usize {
        self.moves.len()
    }

    /// Whether the line has no moves, which a parsed line never has.
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    /// All moves in the full solution line.
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    /// The UCI text of every move in the solution line.
    pub fn ucis(&self) -> &[String] {
        &self.ucis
    }

    /// The move at `index` in the solution line.
    pub fn move_at(&self, index: usize) -> Option<Move> {
        self.moves.get(index).copied()
    }

    /// The UCI text of the move at `index` in the solution line.
    pub fn uci_at(&self, index: usize) -> Option<&str> {
        self.ucis.get(index).map(String::as_str)
    }
}

fn parse_start(fen: &str) -> Result<Chess, PuzzleLineError> {
    let parsed = Fen::from_str(fen.trim()).map_err(|_| PuzzleLineError::InvalidFen)?;
    let mode = CastlingMode::detect(parsed.as_setup());
    parsed
        .into_position::<Chess>(mode)
        .map_err(|_| PuzzleLineError::InvalidFen)
}
