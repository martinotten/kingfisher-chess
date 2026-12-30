//! The piece and target squares of the next solution move.

use shakmaty::Move;
use shakmaty::uci::UciMove;

/// The first hint step: which piece moves where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveHint {
    /// Move in UCI notation.
    pub uci: String,
    /// Origin square name, such as `e2`.
    pub from: String,
    /// Destination square name, such as `e4`.
    pub to: String,
}

impl MoveHint {
    /// Builds a hint from a legal move.
    pub fn from_move(mv: Move) -> Self {
        let uci = UciMove::from_move(mv, shakmaty::CastlingMode::Standard).to_string();
        let from = uci.get(..2).unwrap_or_default().to_owned();
        let to = uci.get(2..4).unwrap_or_default().to_owned();
        Self { uci, from, to }
    }
}
