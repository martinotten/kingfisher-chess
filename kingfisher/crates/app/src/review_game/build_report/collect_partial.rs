//! Incrementally updates the partial review as positions arrive.

use std::collections::BTreeMap;

use kingfisher_domain::game_tree::Glyph;

use super::super::read_engine_lines::PositionEvaluation;
use super::super::read_mainline::MainlineData;
use super::compute_ratings::aggregate_rating;
use super::{MoveReport, PartialReview, prepare_moves};

pub(crate) struct PartialTracker {
    moves: Vec<MoveReport>,
    glyphs: Vec<Vec<Glyph>>,
}

impl PartialTracker {
    pub(crate) fn new(data: &MainlineData, analyses: &BTreeMap<usize, PositionEvaluation>) -> Self {
        let (moves, glyphs) = prepare_moves(data, analyses);
        Self { moves, glyphs }
    }

    pub(crate) fn update(
        &mut self,
        index: usize,
        data: &MainlineData,
        analyses: &BTreeMap<usize, PositionEvaluation>,
    ) {
        let count = self.moves.len();
        if count == 0 {
            return;
        }
        let start = index.saturating_sub(1);
        let end = (index + 1).min(count - 1);
        for move_index in start..=end {
            let report = super::evaluate_move::describe_move(data, analyses, move_index);
            if let Some(glyph) = self.glyphs.get_mut(move_index) {
                *glyph = report
                    .quality
                    .map(|quality| vec![quality.glyph()])
                    .unwrap_or_default();
            }
            if let Some(slot) = self.moves.get_mut(move_index) {
                *slot = report;
            }
        }
    }

    pub(crate) fn snapshot(&self) -> PartialReview {
        PartialReview {
            rating: aggregate_rating(&self.moves),
            moves: self.moves.clone(),
        }
    }
}
