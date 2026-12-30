//! Evaluation chart series in centipawn and WDL modes.

use shakmaty::{Chess, Color, Position};

use crate::game_tree::Glyph;
use crate::position_score::{Score, Wdl};

use super::RatedMove;
use super::calculate_scores::{
    Centipawns, WinChance, calculate_win_chance, normalize_score, resolve_score,
};
use super::detect_phases::{GamePhases, detect_game_phases};
use super::grade_move::{MoveQuality, annotations_from_glyphs};

/// Which evaluation chart view is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChartMode {
    /// Plots the centipawn curve in `-1..=1`.
    #[default]
    Cp,
    /// Plots White, draw and Black percentages.
    Wdl,
}

/// Value plotted for one point in the active mode.
#[derive(Clone, Debug, PartialEq)]
pub enum PlotValue {
    /// Centipawn-mode chart height.
    Cp(f64),
    /// White win, draw and loss expectation.
    Wdl(Wdl),
}

/// Whether an unscored leaf has a checkmate or stalemate fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    /// The leaf position is checkmate.
    Checkmate,
    /// The leaf position is stalemate.
    Stalemate,
}

/// One move's chart data.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    /// Evaluation attached to the move.
    pub score: Option<Score>,
    /// White-perspective centipawns clamped to +/-1000.
    pub centipawns: Option<Centipawns>,
    /// Mate distance when the score is a mate.
    pub mate: Option<i32>,
    /// Centipawn chart height in `-1..=1`; `None` is a gap.
    pub y_value: Option<f64>,
    /// Win chance derived from the clamped centipawns.
    pub win_chance: Option<WinChance>,
    /// Win, draw and loss expectation when supplied.
    pub wdl: Option<Wdl>,
    /// First annotation glyph, if any.
    pub annotation: Option<Glyph>,
    /// Move quality when the first annotation is basic.
    pub quality: Option<MoveQuality>,
    /// Terminal fallback used for an unscored leaf.
    pub terminal: Option<TerminalKind>,
}

impl ChartPoint {
    /// Plot value in the given mode.
    pub fn plot_value(&self, mode: ChartMode) -> Option<PlotValue> {
        match mode {
            ChartMode::Cp => self.y_value.map(PlotValue::Cp),
            ChartMode::Wdl => self.wdl.map(PlotValue::Wdl),
        }
    }
}

/// Evaluation chart model for a mainline.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    /// Active chart mode.
    pub mode: ChartMode,
    /// Mainline points in move order.
    pub points: Vec<ChartPoint>,
    /// Game phase dividers.
    pub phases: GamePhases,
    /// Fraction of the CP area chart above zero.
    pub gradient_offset: f64,
}

impl ChartSeries {
    /// Whether any point has a non-zero WDL triple.
    pub fn is_wdl_available(&self) -> bool {
        self.points.iter().any(|point| {
            point
                .wdl
                .is_some_and(|wdl| wdl.win != 0 || wdl.draw != 0 || wdl.loss != 0)
        })
    }

    /// Data values in the active mode.
    pub fn plot_values(&self) -> Vec<Option<PlotValue>> {
        self.points
            .iter()
            .map(|point| point.plot_value(self.mode))
            .collect()
    }

    /// Centipawn-mode chart heights.
    pub fn cp_values(&self) -> Vec<Option<f64>> {
        self.points.iter().map(|point| point.y_value).collect()
    }

    /// WDL values.
    pub fn wdl_values(&self) -> Vec<Option<Wdl>> {
        self.points.iter().map(|point| point.wdl).collect()
    }

    /// Finds the point at a zero-based move index.
    pub fn point_at(&self, index: usize) -> Option<&ChartPoint> {
        self.points.get(index)
    }
}

/// Builds the chart series for a mainline.
pub fn build_chart_series(moves: &[RatedMove<'_>], mode: ChartMode) -> ChartSeries {
    let mut points = Vec::with_capacity(moves.len());
    let mut boards = Vec::new();
    for (index, played) in moves.iter().enumerate() {
        if let Some(position) = played.position {
            boards.push(position.clone());
        }
        points.push(build_point(index, moves.len(), played));
    }
    let phases = detect_game_phases(&boards);
    let gradient_offset = gradient_offset(&points);
    ChartSeries {
        mode,
        points,
        phases,
        gradient_offset,
    }
}

fn build_point(index: usize, total: usize, played: &RatedMove<'_>) -> ChartPoint {
    let annotations = annotations_from_glyphs(played.glyphs);
    let annotation = annotations.first().copied();
    let resolved = played
        .score
        .and_then(|score| resolve_score(score, played.position));
    let centipawns = resolved.and_then(|score| normalize_score(score, Color::White));
    let mate = match played.score {
        Some(Score::Mate(mate)) => Some(mate),
        _ => None,
    };
    let (y_value, terminal) =
        chart_value(played.score, resolved, played.position, index + 1 == total);
    ChartPoint {
        score: played.score,
        centipawns,
        mate,
        y_value,
        win_chance: centipawns.map(calculate_win_chance),
        wdl: played.wdl,
        annotation: annotation.map(|annotation| annotation.glyph),
        quality: annotation.and_then(|annotation| annotation.quality),
        terminal,
    }
}

fn chart_value(
    score: Option<Score>,
    resolved: Option<Score>,
    position: Option<&Chess>,
    is_last: bool,
) -> (Option<f64>, Option<TerminalKind>) {
    if let Some(resolved) = resolved {
        let terminal = (score != Some(resolved)).then_some(TerminalKind::Checkmate);
        return (Some(height_for_score(resolved)), terminal);
    }
    if score.is_some() || !is_last {
        return (None, None);
    }
    position.map_or((None, None), terminal_point)
}

fn terminal_point(position: &Chess) -> (Option<f64>, Option<TerminalKind>) {
    if position.is_checkmate() {
        let value = if position.turn() == Color::White {
            -1.0
        } else {
            1.0
        };
        (Some(value), Some(TerminalKind::Checkmate))
    } else if position.is_stalemate() {
        (Some(0.0), Some(TerminalKind::Stalemate))
    } else {
        (None, None)
    }
}

fn height_for_score(score: Score) -> f64 {
    match score {
        Score::Centipawns(cp) => 2.0 / (1.0 + (-0.004 * f64::from(cp)).exp()) - 1.0,
        Score::Mate(mate) => f64::from(mate.signum()),
    }
}

/// Fraction of the area chart above zero.
pub fn gradient_offset(points: &[ChartPoint]) -> f64 {
    let mut data_max = f64::NEG_INFINITY;
    let mut data_min = f64::INFINITY;
    for point in points {
        let value = point.y_value.unwrap_or(0.0);
        data_max = data_max.max(value);
        data_min = data_min.min(value);
    }
    if data_max <= 0.0 {
        return 0.0;
    }
    if data_min >= 0.0 {
        return 1.0;
    }
    data_max / (data_max - data_min)
}
