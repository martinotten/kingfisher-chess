//! Incrementally updates the partial review as positions arrive.

use std::collections::BTreeMap;

use super::super::read_engine_lines::PositionEvaluation;
use super::super::read_mainline::MainlineData;
use super::compute_ratings::aggregate_rating;
use super::{MoveReport, PartialReview, prepare_moves};

pub(crate) struct PartialTracker {
    moves: Vec<MoveReport>,
}

impl PartialTracker {
    pub(crate) fn new(data: &MainlineData, analyses: &BTreeMap<usize, PositionEvaluation>) -> Self {
        Self {
            moves: prepare_moves(data, analyses),
        }
    }

    pub(crate) fn update(
        &mut self,
        index: usize,
        data: &MainlineData,
        analyses: &BTreeMap<usize, PositionEvaluation>,
    ) {
        // The position counts for the move before it, the move from it, and as the
        // evaluation two moves ago for the one after that.
        for move_index in index.saturating_sub(1)..=index + 1 {
            if let Some(slot) = self.moves.get_mut(move_index) {
                *slot = super::evaluate_move::describe_move(data, analyses, move_index);
            }
        }
    }

    pub(crate) fn snapshot(&self) -> PartialReview {
        PartialReview {
            rating: aggregate_rating(&self.moves),
            moves: self.judged().cloned().collect(),
        }
    }

    /// A move is judged once the positions before and after it are known.
    fn judged(&self) -> impl Iterator<Item = &MoveReport> {
        self.moves.iter().filter(|report| report.accuracy.is_some())
    }
}
