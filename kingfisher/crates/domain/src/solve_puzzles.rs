//! Chess rules of a puzzle: its legal solution line, accepted moves and hints.

mod describe_hint;
mod judge_move;
mod parse_line;
mod parse_move;

pub use describe_hint::MoveHint;
pub use judge_move::{MoveJudgement, judge_move};
pub use parse_line::{PuzzleLine, PuzzleLineError};
pub use parse_move::parse_move;
