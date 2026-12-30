//! Win chance, accuracy, move quality, game phases and evaluation charts.

use shakmaty::{Chess, Color};

mod build_series;
mod calculate_scores;
mod detect_phases;
mod grade_game;
mod grade_move;

pub use build_series::{
    ChartMode, ChartPoint, ChartSeries, PlotValue, TerminalKind, build_chart_series,
    gradient_offset,
};
pub use calculate_scores::{
    Accuracy, Centipawns, Eval, INITIAL_EVAL, MoveRating, WinChance, calculate_accuracy,
    calculate_centipawn_loss, calculate_win_chance, harmonic_mean, mean, normalize_score,
    rate_move,
};
pub use detect_phases::{
    ENDGAME_LABEL_KEY, GamePhase, GamePhases, MIDDLEGAME_LABEL_KEY, PhaseMarker,
    count_majors_and_minors, detect_game_phases, has_sparse_backrank, measure_mixedness,
    mixedness_region_score,
};
pub use grade_game::{GameRating, rate_game};
pub use grade_move::{
    Annotation, MoveContext, MoveQuality, RankedMove, annotation_for_glyph, annotation_for_nag,
    annotations_from_nags, judge_move,
};

/// One mainline move with everything the rating and chart functions need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RatedMove<'a> {
    /// Move SAN.
    pub san: &'a str,
    /// Side that played the move.
    pub side: Color,
    /// Full-move number.
    pub move_number: u32,
    /// Evaluation after the move, from White's point of view.
    pub score: Option<Eval>,
    /// Optional engine WDL triple in tenths of a percent.
    pub wdl: Option<[f64; 3]>,
    /// Numeric annotation glyphs attached to the move.
    pub nags: &'a [u8],
    /// Position after the move, used for mate-zero resolution, terminal
    /// fallbacks and phase detection.
    pub position: Option<&'a Chess>,
}

impl<'a> RatedMove<'a> {
    /// Creates a move with no WDL, NAGs or position.
    pub fn new(san: &'a str, side: Color, move_number: u32, score: Option<Eval>) -> Self {
        Self {
            san,
            side,
            move_number,
            score,
            wdl: None,
            nags: &[],
            position: None,
        }
    }
}
