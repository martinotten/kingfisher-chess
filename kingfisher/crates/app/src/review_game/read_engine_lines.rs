//! Turns raw engine lines into a validated evaluation of one position.

use std::collections::BTreeMap;

use kingfisher_domain::position_score::{Score, Wdl};
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Move, Position};

use crate::run_engine::{BestMove, SearchLine};

use super::error::ReviewFailure;

/// One validated engine line with the moves played into SAN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EvaluatedLine {
    pub(super) rank: u16,
    pub(super) score: Score,
    pub(super) wdl: Option<Wdl>,
    pub(super) moves: Vec<Move>,
    pub(super) sans: Vec<String>,
}

/// The usable lines of one searched position, best rank first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PositionEvaluation {
    pub(super) lines: Vec<EvaluatedLine>,
    restricted: Option<EvaluatedLine>,
}

impl PositionEvaluation {
    /// Score of the best line, from White's point of view.
    pub(super) fn top_score(&self) -> Option<Score> {
        self.lines.first().map(|line| line.score)
    }

    /// Win/draw/loss expectation of the best line.
    pub(super) fn top_wdl(&self) -> Option<Wdl> {
        self.lines.first().and_then(|line| line.wdl)
    }

    /// Best line's moves, the first one is the best move.
    pub(super) fn best_line(&self) -> Option<&EvaluatedLine> {
        self.lines.first()
    }

    /// The line whose first move is `played`, including a restricted search.
    pub(super) fn line_for_move(&self, played: Move) -> Option<&EvaluatedLine> {
        self.lines
            .iter()
            .find(|line| line.moves.first() == Some(&played))
            .or_else(|| {
                self.restricted
                    .as_ref()
                    .filter(|line| line.moves.first() == Some(&played))
            })
    }

    /// Attaches the verified played-move line from a restricted search.
    pub(super) fn with_restricted(mut self, line: EvaluatedLine) -> Self {
        self.restricted = Some(line);
        self
    }
}

/// Validates the engine's best move and lines for `position`.
pub(super) fn build_evaluation(
    position: &Chess,
    raw_lines: &BTreeMap<u16, SearchLine>,
    end: &BestMove,
) -> Result<PositionEvaluation, ReviewFailure> {
    validate_best_move(position, end)?;
    let mut lines: Vec<EvaluatedLine> = raw_lines
        .values()
        .filter_map(|line| validate_line(position, line))
        .collect();
    lines.sort_by_key(|line| line.rank);
    if lines.is_empty() {
        return Err(ReviewFailure::InvalidEvaluation);
    }
    Ok(PositionEvaluation {
        lines,
        restricted: None,
    })
}

fn validate_best_move(position: &Chess, end: &BestMove) -> Result<(), ReviewFailure> {
    match end {
        BestMove::Move(mv) if position.is_legal(*mv) => Ok(()),
        _ => Err(ReviewFailure::InvalidEvaluation),
    }
}

fn validate_line(position: &Chess, line: &SearchLine) -> Option<EvaluatedLine> {
    let mut current = position.clone();
    let mut moves = Vec::new();
    let mut sans = Vec::new();
    for mv in &line.pv {
        if !current.is_legal(*mv) {
            break;
        }
        let san = SanPlus::from_move(current.clone(), *mv).to_string();
        let next = current.clone().play(*mv).unwrap_or(current.clone());
        moves.push(*mv);
        sans.push(san);
        current = next;
    }
    if moves.is_empty() {
        return None;
    }
    Some(EvaluatedLine {
        rank: line.multipv.get(),
        score: line.score,
        wdl: line.wdl,
        moves,
        sans,
    })
}
