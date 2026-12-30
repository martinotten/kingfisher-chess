//! Decides whether a legal move solves the current puzzle step.

use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position};

/// How a legal move is judged at one puzzle step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveJudgement {
    /// The move is the listed solution move or any checkmating move.
    Correct {
        /// Whether the move immediately checkmates.
        checkmate: bool,
    },
    /// The move is legal but does not solve this step.
    Wrong,
}

/// Judges `mv` in `position` against the listed solution move.
pub fn judge_move(position: &Chess, expected: Option<&str>, mv: Move) -> MoveJudgement {
    let next = position.clone().play(mv).ok();
    let checkmate = next.as_ref().is_some_and(Position::is_checkmate);
    if checkmate {
        return MoveJudgement::Correct { checkmate: true };
    }
    let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
    if expected.is_some_and(|listed| listed.eq_ignore_ascii_case(&uci)) {
        MoveJudgement::Correct { checkmate: false }
    } else {
        MoveJudgement::Wrong
    }
}
