//! Win chance, accuracy, move quality, game phases and evaluation charts.

use shakmaty::{Chess, Color};

use crate::position_score::{Score, Wdl};

mod build_series;
mod calculate_scores;
mod detect_phases;
mod detect_sacrifice;
mod grade_game;
mod grade_move;

pub use build_series::{ChartPoint, ChartSeries, build_chart_series};
pub use calculate_scores::{
    Accuracy, Centipawns, MoveRating, calculate_accuracy, calculate_centipawn_loss,
    calculate_win_chance, harmonic_mean, mean, normalize_score, rate_move,
};
pub use detect_phases::{
    GamePhase, GamePhases, PhaseMarker, count_majors_and_minors, detect_game_phases,
    has_sparse_backrank, measure_mixedness, mixedness_region_score,
};
pub use detect_sacrifice::is_sacrifice;
pub use grade_game::GameRating;
pub use grade_move::{MoveContext, MoveQuality, RankedMove, judge_move, judge_move_with};

/// One mainline move with everything the rating and chart functions need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RatedMove<'a> {
    /// Side that played the move.
    pub side: Color,
    /// Evaluation after the move, from White's point of view.
    pub score: Option<Score>,
    /// Optional win, draw and loss expectation.
    pub wdl: Option<Wdl>,
    /// Position after the move, used for mate-zero resolution, terminal
    /// fallbacks and phase detection.
    pub position: Option<&'a Chess>,
}

impl<'a> RatedMove<'a> {
    /// Creates a move with no expectation or position.
    pub fn new(side: Color, score: Option<Score>) -> Self {
        Self {
            side,
            score,
            wdl: None,
            position: None,
        }
    }
}
