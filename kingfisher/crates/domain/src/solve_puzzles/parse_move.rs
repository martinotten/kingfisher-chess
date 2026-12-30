//! Converts one UCI move token into a legal chess move.

use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move};

use super::parse_line::PuzzleLineError;

/// Parses `text` as a legal move in `position`; accepts standard castling
/// notation such as `e1g1` and promotion suffixes such as `e7e8q`.
pub fn parse_move(position: &Chess, text: &str) -> Option<Move> {
    let token = text.trim().to_ascii_lowercase();
    let uci = UciMove::from_ascii(token.as_bytes()).ok()?;
    uci.to_move(position).ok()
}

pub(super) fn parse_move_pair(position: &Chess, token: &str) -> Result<Move, PuzzleLineError> {
    parse_move(position, token).ok_or(PuzzleLineError::IllegalMove)
}
