//! Accuracy, centipawn loss and move-quality counts of a game or a part of it.

use shakmaty::Color;

use super::calculate_scores::{Accuracy, Centipawns};
use super::grade_move::MoveQuality;

/// Rating summary of a game; `None` means the side has no rated moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameRating {
    /// Mean centipawn loss for White.
    pub white_centipawn_loss: Option<Centipawns>,
    /// Mean centipawn loss for Black.
    pub black_centipawn_loss: Option<Centipawns>,
    /// Harmonic mean of White's move accuracies.
    pub white_accuracy: Option<Accuracy>,
    /// Harmonic mean of Black's move accuracies.
    pub black_accuracy: Option<Accuracy>,
    /// Quality counts for White in [`MoveQuality::BASIC`] order.
    pub white_qualities: [usize; 6],
    /// Quality counts for Black in [`MoveQuality::BASIC`] order.
    pub black_qualities: [usize; 6],
}

impl GameRating {
    /// Number of quality annotations for one side.
    pub fn quality_count(&self, side: Color, quality: MoveQuality) -> usize {
        let counts = match side {
            Color::White => &self.white_qualities,
            Color::Black => &self.black_qualities,
        };
        let slot = quality.index();
        let mut found = 0;
        for (index, count) in counts.iter().enumerate() {
            if index == slot {
                found = *count;
            }
        }
        found
    }
}
