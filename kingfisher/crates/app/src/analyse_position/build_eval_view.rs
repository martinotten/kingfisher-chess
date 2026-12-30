//! Pure values the UI uses for the evaluation bar and board arrows.

use std::collections::BTreeMap;

use shakmaty::{Move, Square};

use crate::run_engine::{Score, SearchLine};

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
        Score::Centipawns(_) => white_win_chance(score) as f32,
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

fn white_win_chance(score: Score) -> f64 {
    let centipawns = match score {
        Score::Centipawns(cp) => f64::from(cp.clamp(-1000, 1000)),
        Score::Mate(mate) => {
            if mate > 0 {
                1000.0
            } else {
                -1000.0
            }
        }
    };
    50.0 + 50.0 * (2.0 / (1.0 + (-0.00368208 * centipawns).exp()) - 1.0)
}

/// One engine line as consumed by the arrow builder.
#[derive(Clone, Debug, PartialEq)]
pub struct EvalLine {
    /// Principal variation in typed moves.
    pub pv: Vec<Move>,
    /// White win chance in percent.
    pub win_chance: f64,
}

impl EvalLine {
    /// Builds an arrow input from one streamed engine line.
    pub fn from_search_line(line: &SearchLine) -> Self {
        Self {
            pv: line.pv.clone(),
            win_chance: white_win_chance(line.score),
        }
    }
}

/// Brush of an evaluation arrow, following the four engine colour slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvalArrowBrush {
    /// Strong blue.
    StrongBlue,
    /// Pale blue.
    PaleBlue,
    /// Strong green.
    StrongGreen,
    /// Pale green.
    PaleGreen,
    /// Strong red.
    StrongRed,
    /// Pale red.
    PaleRed,
    /// Strong yellow.
    StrongYellow,
    /// Pale yellow.
    PaleYellow,
}

impl EvalArrowBrush {
    /// Returns the brush for an engine slot and whether the line is its best.
    pub fn for_slot(slot: usize, strong: bool) -> Option<Self> {
        Some(match (slot, strong) {
            (0, true) => Self::StrongBlue,
            (0, false) => Self::PaleBlue,
            (1, true) => Self::StrongGreen,
            (1, false) => Self::PaleGreen,
            (2, true) => Self::StrongRed,
            (2, false) => Self::PaleRed,
            (3, true) => Self::StrongYellow,
            (3, false) => Self::PaleYellow,
            _ => return None,
        })
    }
}

/// One arrow to draw on the board.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvalArrow {
    /// Origin square.
    pub from: Square,
    /// Destination square.
    pub to: Square,
    /// Colour brush.
    pub brush: EvalArrowBrush,
    /// Stroke width relative to the other arrows.
    pub line_width: f32,
}

fn line_width(win_chance_drop: f64) -> f32 {
    if win_chance_drop < 2.5 {
        11.0
    } else if win_chance_drop < 5.0 {
        7.5
    } else {
        4.0
    }
}

#[derive(Clone, Copy)]
struct ArrowStyle {
    brush: EvalArrowBrush,
    width: f32,
}

fn append_line(arrows: &mut Vec<EvalArrow>, pv: &[Move], count: usize, style: ArrowStyle) {
    let mut previous_destination: Option<Square> = None;
    for mv in pv.iter().step_by(2).take(count) {
        let Some(from) = mv.from() else {
            break;
        };
        let to = mv.to();
        if let Some(previous) = previous_destination
            && from != previous
        {
            break;
        }
        if arrows
            .iter()
            .any(|arrow| arrow.from == from && arrow.to == to)
        {
            break;
        }
        arrows.push(EvalArrow {
            from,
            to,
            brush: style.brush,
            line_width: style.width,
        });
        previous_destination = Some(to);
    }
}

/// Builds the ordered evaluation arrows for the active engines.
pub fn build_eval_arrows(
    arrows: &BTreeMap<usize, Vec<EvalLine>>,
    consecutive: bool,
) -> Vec<EvalArrow> {
    let mut shapes = Vec::new();
    for (&slot, lines) in arrows {
        let Some(best) = lines.first() else {
            continue;
        };
        for (index, line) in lines.iter().enumerate() {
            let is_best = index == 0;
            let Some(brush) = EvalArrowBrush::for_slot(slot, is_best) else {
                continue;
            };
            let count = if is_best && consecutive { 3 } else { 1 };
            let style = ArrowStyle {
                brush,
                width: line_width(best.win_chance - line.win_chance),
            };
            append_line(&mut shapes, &line.pv, count, style);
        }
    }
    shapes
}

/// Filters near-best lines per engine and builds their board arrows.
pub fn arrows_for_lines(
    engines: &BTreeMap<usize, &[SearchLine]>,
    consecutive: bool,
) -> Vec<EvalArrow> {
    let mut lines_by_slot = BTreeMap::new();
    for (&slot, lines) in engines {
        let Some(best) = lines.first() else {
            continue;
        };
        let best_chance = white_win_chance(best.score);
        let lines: Vec<EvalLine> = lines
            .iter()
            .filter(|line| within_arrow_cutoff(best_chance, white_win_chance(line.score)))
            .map(EvalLine::from_search_line)
            .collect();
        lines_by_slot.insert(slot, lines);
    }
    build_eval_arrows(&lines_by_slot, consecutive)
}

pub(super) fn within_arrow_cutoff(best: f64, candidate: f64) -> bool {
    best - candidate < 10.0
}
