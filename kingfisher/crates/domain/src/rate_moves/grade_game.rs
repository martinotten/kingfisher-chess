//! Per-game accuracy, centipawn loss and move-quality counts.

use shakmaty::Color;

use super::RatedMove;
use super::calculate_scores::{
    Accuracy, Centipawns, Eval, harmonic_mean, mean, rate_move, resolve_score,
};
use super::grade_move::{MoveQuality, annotation_for_nag};

/// Rating summary of a game.
#[derive(Clone, Debug, PartialEq)]
pub struct GameRating {
    /// Mean centipawn loss for White.
    pub white_centipawn_loss: Centipawns,
    /// Mean centipawn loss for Black.
    pub black_centipawn_loss: Centipawns,
    /// Harmonic mean of White's move accuracies.
    pub white_accuracy: Accuracy,
    /// Harmonic mean of Black's move accuracies.
    pub black_accuracy: Accuracy,
    /// Quality counts for White in [`MoveQuality::BASIC`] order.
    pub white_qualities: [usize; 6],
    /// Quality counts for Black in [`MoveQuality::BASIC`] order.
    pub black_qualities: [usize; 6],
}

impl Default for GameRating {
    fn default() -> Self {
        Self {
            white_centipawn_loss: Centipawns(0.0),
            black_centipawn_loss: Centipawns(0.0),
            white_accuracy: Accuracy::from_raw(0.0),
            black_accuracy: Accuracy::from_raw(0.0),
            white_qualities: [0; 6],
            black_qualities: [0; 6],
        }
    }
}

impl GameRating {
    /// Whether both sides have a positive accuracy worth showing.
    pub fn shows_accuracy_cards(&self) -> bool {
        self.white_accuracy.value() > 0.0 && self.black_accuracy.value() > 0.0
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
pub fn rate_game(moves: &[RatedMove<'_>], starting_score: Eval) -> GameRating {
    if moves.is_empty() {
        return GameRating::default();
    }
    let mut rating = GameRating::default();
    let mut white_cpl = Vec::new();
    let mut black_cpl = Vec::new();
    let mut white_accuracy = Vec::new();
    let mut black_accuracy = Vec::new();
    let mut previous = starting_score;
    for played in moves {
        count_qualities(&mut rating, played.side, played.nags);
        if let Some(score) = played.score {
            let resolved = resolve_score(score, played.position);
            let move_rating = rate_move(previous, resolved, played.side);
            let side_cpl = &mut side_lists(played.side, &mut white_cpl, &mut black_cpl);
            side_cpl.push(move_rating.centipawn_loss.value());
            let side_accuracy =
                &mut side_lists(played.side, &mut white_accuracy, &mut black_accuracy);
            side_accuracy.push(move_rating.accuracy.value());
            previous = resolved;
        }
    }
    rating.white_centipawn_loss = Centipawns(mean(&white_cpl));
    rating.black_centipawn_loss = Centipawns(mean(&black_cpl));
    rating.white_accuracy = Accuracy::from_raw(harmonic_mean(&white_accuracy));
    rating.black_accuracy = Accuracy::from_raw(harmonic_mean(&black_accuracy));
    rating
}

fn side_lists<'a>(
    side: Color,
    white: &'a mut Vec<f64>,
    black: &'a mut Vec<f64>,
) -> &'a mut Vec<f64> {
    match side {
        Color::White => white,
        Color::Black => black,
    }
}

fn count_qualities(rating: &mut GameRating, side: Color, nags: &[u8]) {
    let counts = match side {
        Color::White => &mut rating.white_qualities,
        Color::Black => &mut rating.black_qualities,
    };
    for &nag in nags {
        let Some(annotation) = annotation_for_nag(nag) else {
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
