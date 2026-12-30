//! Per-game accuracy, centipawn loss and move-quality counts.

use shakmaty::Color;

use crate::game_tree::Glyph;
use crate::position_score::Score;

use super::RatedMove;
use super::calculate_scores::{
    Accuracy, Centipawns, harmonic_mean, mean, rate_move, resolve_score,
};
use super::grade_move::{MoveQuality, annotation_for_glyph};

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
    /// Whether both sides have a positive accuracy worth showing.
    pub fn shows_accuracy_cards(&self) -> bool {
        let (Some(white), Some(black)) = (self.white_accuracy, self.black_accuracy) else {
            return false;
        };
        white.value() > 0.0 && black.value() > 0.0
    }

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

/// Rates a game from its mainline moves and the evaluation before the first
/// move. Unscored moves are skipped while keeping the previous evaluation.
pub fn rate_game(moves: &[RatedMove<'_>], starting_score: Score) -> GameRating {
    let mut rating = GameRating::default();
    let mut samples = Samples::default();
    let mut previous = starting_score;
    for played in moves {
        count_qualities(&mut rating, played.side, played.glyphs);
        let Some(score) = played.score else {
            continue;
        };
        let Some(resolved) = resolve_score(score, played.position) else {
            continue;
        };
        let Some(move_rating) = rate_move(previous, resolved, played.side) else {
            continue;
        };
        samples.push(played.side, move_rating);
        previous = resolved;
    }
    rating.white_centipawn_loss = mean(&samples.white_cpl).and_then(Centipawns::new);
    rating.black_centipawn_loss = mean(&samples.black_cpl).and_then(Centipawns::new);
    rating.white_accuracy = harmonic_mean(&samples.white_accuracy).and_then(Accuracy::from_percent);
    rating.black_accuracy = harmonic_mean(&samples.black_accuracy).and_then(Accuracy::from_percent);
    rating
}

#[derive(Default)]
struct Samples {
    white_cpl: Vec<f64>,
    black_cpl: Vec<f64>,
    white_accuracy: Vec<f64>,
    black_accuracy: Vec<f64>,
}

impl Samples {
    fn push(&mut self, side: Color, rating: super::MoveRating) {
        let (cpl, accuracy) = match side {
            Color::White => (&mut self.white_cpl, &mut self.white_accuracy),
            Color::Black => (&mut self.black_cpl, &mut self.black_accuracy),
        };
        cpl.push(rating.centipawn_loss.value());
        accuracy.push(rating.accuracy.value());
    }
}

fn count_qualities(rating: &mut GameRating, side: Color, glyphs: &[Glyph]) {
    let counts = match side {
        Color::White => &mut rating.white_qualities,
        Color::Black => &mut rating.black_qualities,
    };
    for &glyph in glyphs {
        let Some(annotation) = annotation_for_glyph(glyph) else {
            continue;
        };
        let Some(quality) = annotation.quality else {
            continue;
        };
        increment_quality(counts, quality);
    }
}

fn increment_quality(counts: &mut [usize; 6], quality: MoveQuality) {
    let slot = quality.index();
    for (index, count) in counts.iter_mut().enumerate() {
        if index == slot {
            *count += 1;
        }
    }
}
