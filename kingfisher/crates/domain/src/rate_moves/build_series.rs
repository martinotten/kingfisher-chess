//! Heights and expectations of the evaluation chart.

use shakmaty::{Chess, Color, Position};

use crate::position_score::{Score, Wdl};

use super::RatedMove;
use super::calculate_scores::resolve_score;
use super::detect_phases::{GamePhases, detect_game_phases};

/// One move's chart data.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    /// Evaluation attached to the move.
    pub score: Option<Score>,
    /// Centipawn chart height in `-1..=1`; `None` is a gap.
    pub y_value: Option<f64>,
    /// Win, draw and loss expectation when supplied.
    pub wdl: Option<Wdl>,
}

/// Evaluation chart model for a mainline.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    /// Mainline points in move order.
    pub points: Vec<ChartPoint>,
    /// Game phase dividers.
    pub phases: GamePhases,
}

impl ChartSeries {
    /// Whether any point has a non-zero win, draw and loss expectation.
    pub fn is_wdl_available(&self) -> bool {
        self.points.iter().any(|point| {
            point
                .wdl
                .is_some_and(|wdl| wdl.win != 0 || wdl.draw != 0 || wdl.loss != 0)
        })
    }
}

/// Builds the chart series for a mainline.
pub fn build_chart_series(moves: &[RatedMove<'_>]) -> ChartSeries {
    let boards: Vec<Chess> = moves
        .iter()
        .filter_map(|played| played.position.cloned())
        .collect();
    let last = moves.len().saturating_sub(1);
    let points = moves
        .iter()
        .enumerate()
        .map(|(index, played)| ChartPoint {
            score: played.score,
            y_value: chart_height(played, index == last),
            wdl: played.wdl,
        })
        .collect();
    ChartSeries {
        points,
        phases: detect_game_phases(&boards),
    }
}

fn chart_height(played: &RatedMove<'_>, is_last: bool) -> Option<f64> {
    match played.score {
        Some(score) => resolve_score(score, played.position).map(height_for_score),
        None if is_last => played.position.and_then(final_height),
        None => None,
    }
}

/// The height of a finished game that has no evaluation.
fn final_height(position: &Chess) -> Option<f64> {
    if position.is_checkmate() {
        Some(if position.turn() == Color::White {
            -1.0
        } else {
            1.0
        })
    } else {
        position.is_stalemate().then_some(0.0)
    }
}

fn height_for_score(score: Score) -> f64 {
    match score {
        Score::Centipawns(cp) => 2.0 / (1.0 + (-0.004 * f64::from(cp)).exp()) - 1.0,
        Score::Mate(mate) => f64::from(mate.signum()),
    }
}
