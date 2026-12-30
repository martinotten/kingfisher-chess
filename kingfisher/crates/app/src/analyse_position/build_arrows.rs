//! Pure best-move arrows with their relative strength for the board.

use std::collections::BTreeMap;

use shakmaty::{Move, Square};

use kingfisher_domain::rate_moves::white_win_chance;

use crate::run_engine::SearchLine;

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
            win_chance: white_win_chance(line.score).value(),
        }
    }
}

/// One arrow to draw on the board.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvalArrow {
    /// Origin square.
    pub from: Square,
    /// Destination square.
    pub to: Square,
    /// Engine colour slot, from zero to three.
    pub slot: usize,
    /// Whether this is the engine's best line.
    pub best: bool,
    /// Win chance the moving side loses compared with the engine's best line.
    pub win_chance_loss: f64,
}

struct ArrowSpec {
    slot: usize,
    best: bool,
    win_chance_loss: f64,
}

fn append_line(arrows: &mut Vec<EvalArrow>, pv: &[Move], count: usize, spec: &ArrowSpec) {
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
            slot: spec.slot,
            best: spec.best,
            win_chance_loss: spec.win_chance_loss,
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
            let count = if is_best && consecutive { 3 } else { 1 };
            let spec = ArrowSpec {
                slot,
                best: is_best,
                win_chance_loss: (best.win_chance - line.win_chance).abs(),
            };
            append_line(&mut shapes, &line.pv, count, &spec);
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
        let best_chance = white_win_chance(best.score).value();
        let lines: Vec<EvalLine> = lines
            .iter()
            .filter(|line| within_arrow_cutoff(best_chance, white_win_chance(line.score).value()))
            .map(EvalLine::from_search_line)
            .collect();
        lines_by_slot.insert(slot, lines);
    }
    build_eval_arrows(&lines_by_slot, consecutive)
}

/// Both chances are White's, so a worse move of Black has the higher one.
pub(super) fn within_arrow_cutoff(best: f64, candidate: f64) -> bool {
    (best - candidate).abs() < 10.0
}
