//! Evaluation chart series in centipawn and WDL modes.

use shakmaty::{Chess, Color, Position};

use super::RatedMove;
use super::calculate_scores::{
    Centipawns, Eval, WinChance, calculate_win_chance, normalize_score, resolve_score,
};
use super::detect_phases::{GamePhases, detect_game_phases};
use super::grade_move::{Annotation, MoveQuality, annotations_from_nags};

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
    /// Raw White/draw/Black WDL triple in tenths of a percent.
    Wdl([f64; 3]),
}

/// Whether an unscored leaf has a checkmate or stalemate fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    /// The leaf position is checkmate.
    Checkmate,
    /// The leaf position is stalemate.
    Stalemate,
}

/// One move's chart point.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    /// One-based half-move number.
    pub ply: usize,
    /// Zero-based index in the series.
    pub data_index: usize,
    /// Full-move number.
    pub move_number: u32,
    /// Side that played the move.
    pub side: Color,
    /// Move SAN.
    pub san: String,
    /// Move label with move number and annotations.
    pub label: String,
    /// Evaluation attached to the move.
    pub score: Option<Eval>,
    /// White-perspective centipawns clamped to +/-1000.
    pub centipawns: Option<Centipawns>,
    /// Mate distance when the score is a mate.
    pub mate: Option<i32>,
    /// Centipawn chart height in `-1..=1`; `None` is a gap.
    pub y_value: Option<f64>,
    /// Win chance derived from the clamped centipawns.
    pub win_chance: Option<WinChance>,
    /// Raw WDL triple in tenths of a percent when supplied.
    pub wdl: Option<[f64; 3]>,
    /// First annotation glyph, if any.
    pub annotation: Option<&'static str>,
    /// Canonical NAG of the first annotation.
    pub annotation_nag: Option<u8>,
    /// Move quality when the first annotation is basic.
    pub quality: Option<MoveQuality>,
    /// Terminal fallback used for an unscored leaf.
    pub terminal: Option<TerminalKind>,
}

impl ChartPoint {
    /// WDL percentages for a tooltip.
    pub fn wdl_percentages(&self) -> Option<[f64; 3]> {
        self.wdl.map(|wdl| {
            let [white, draw, black] = wdl;
            [white / 10.0, draw / 10.0, black / 10.0]
        })
    }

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
                .is_some_and(|wdl| wdl.iter().any(|value| *value != 0.0))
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

    /// Raw WDL triples.
    pub fn wdl_values(&self) -> Vec<Option<[f64; 3]>> {
        self.points.iter().map(|point| point.wdl).collect()
    }

    /// Finds the point at a zero-based data index.
    pub fn point_for_index(&self, data_index: usize) -> Option<&ChartPoint> {
        self.points
            .iter()
            .find(|point| point.data_index == data_index)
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
    let annotations = annotations_from_nags(played.nags);
    let annotation = annotations.first().copied();
    let score = played.score;
    let resolved = score.map(|score| resolve_score(score, played.position));
    let centipawns = resolved.map(|resolved| normalize_score(resolved, Color::White));
    let mate = match score {
        Some(Eval::Mate(mate)) => Some(mate),
        _ => None,
    };
    let (y_value, terminal) = chart_value(score, resolved, played.position, index + 1 == total);
    let ply = index + 1;
    let label = move_label(played.move_number, played.side, played.san, &annotations);
    ChartPoint {
        ply,
        data_index: index,
        move_number: played.move_number,
        side: played.side,
        san: played.san.to_string(),
        label,
        score,
        centipawns,
        mate,
        y_value,
        win_chance: centipawns.map(calculate_win_chance),
        wdl: played.wdl,
        annotation: annotation.map(|annotation| annotation.glyph),
        annotation_nag: annotation.map(|annotation| annotation.nag),
        quality: annotation.and_then(|annotation| annotation.quality),
        terminal,
    }
}

fn move_label(move_number: u32, side: Color, san: &str, annotations: &[Annotation]) -> String {
    let dots = if side == Color::White { "" } else { ".." };
    let suffixes: Vec<&str> = annotations
        .iter()
        .map(|annotation| annotation.glyph)
        .collect();
    format!("{move_number}.{dots} {san}{}", suffixes.join(","))
}

fn chart_value(
    score: Option<Eval>,
    resolved: Option<Eval>,
    position: Option<&Chess>,
    is_last: bool,
) -> (Option<f64>, Option<TerminalKind>) {
    if let Some(resolved) = resolved {
        let terminal = (score != Some(resolved)).then_some(TerminalKind::Checkmate);
        return (chart_height_for_score(resolved), terminal);
    }
    if !is_last {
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

fn chart_height_for_score(score: Eval) -> Option<f64> {
    match score {
        Eval::Centipawns(cp) => Some(2.0 / (1.0 + (-0.004 * cp.0).exp()) - 1.0),
        Eval::Mate(0) => None,
        Eval::Mate(mate) => Some(f64::from(mate.signum())),
    }
}

/// Fraction of the area chart above zero.
pub fn gradient_offset(points: &[ChartPoint]) -> f64 {
    let mut data_max = f64::NEG_INFINITY;
    let mut data_min = f64::INFINITY;
    for point in points {
        let value = point.y_value.unwrap_or(0.0);
        if value.is_nan() {
            data_max = f64::NAN;
            data_min = f64::NAN;
        } else {
            data_max = data_max.max(value);
            data_min = data_min.min(value);
        }
    }
    if data_max <= 0.0 {
        return 0.0;
    }
    if data_min >= 0.0 {
        return 1.0;
    }
    data_max / (data_max - data_min)
}
