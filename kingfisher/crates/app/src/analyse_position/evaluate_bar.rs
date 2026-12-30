//! Pure values the UI uses for the evaluation bar.

use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::white_win_chance;

/// White's point of view of one score for the evaluation bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarEvaluation {
    /// White's percentage of the bar, from 0 to 100.
    pub white_percent: f32,
    /// Mate distance when the score is a mate.
    pub mate: Option<i32>,
}

/// Converts a White-perspective score into values for the evaluation bar.
pub fn evaluate_bar(score: Score) -> BarEvaluation {
    let white_percent = match score {
        Score::Centipawns(_) => white_win_chance(score).value() as f32,
        Score::Mate(mate) if mate > 0 => 100.0,
        Score::Mate(_) => 0.0,
    };
    let mate = match score {
        Score::Mate(mate) => Some(mate),
        Score::Centipawns(_) => None,
    };
    BarEvaluation {
        white_percent,
        mate,
    }
}
