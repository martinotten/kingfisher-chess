//! Score normalisation, win chance, accuracy and centipawn loss.

use shakmaty::{Chess, Color, Position};

use crate::position_score::Score;

/// A finite centipawn value.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Centipawns(f64);

impl Centipawns {
    /// Creates a finite value, rejecting NaN and infinities.
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    /// Numeric centipawn value.
    pub fn value(self) -> f64 {
        self.0
    }

    pub(super) fn finite(value: f64) -> Self {
        Self(value)
    }
}

/// Win probability in the closed interval `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct WinChance(f64);

impl WinChance {
    /// Clamps a finite percentage into `0..=100`.
    pub fn from_percent(value: f64) -> Option<Self> {
        value.is_finite().then(|| Self(value.clamp(0.0, 100.0)))
    }

    /// Numeric percentage.
    pub fn value(self) -> f64 {
        self.0
    }
}

/// Move accuracy in the closed interval `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Accuracy(f64);

impl Accuracy {
    /// Clamps a finite percentage into `0..=100`.
    pub fn from_percent(value: f64) -> Option<Self> {
        value.is_finite().then(|| Self(value.clamp(0.0, 100.0)))
    }

    /// Numeric percentage.
    pub fn value(self) -> f64 {
        self.0
    }

    fn finite(value: f64) -> Self {
        Self(value.clamp(0.0, 100.0))
    }
}

/// Accuracy and centipawn loss of one move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveRating {
    /// Accuracy of the move.
    pub accuracy: Accuracy,
    /// Centipawns lost by the move.
    pub centipawn_loss: Centipawns,
}

/// Neutral evaluation used when a game has no root evaluation.
pub const INITIAL_EVAL: Score = Score::Centipawns(15);

const CP_CEILING: f64 = 1_000.0;

/// Converts a mover-perspective score into clamped centipawns.
///
/// Mate scores are pinned to +/-1000. An unresolved mate zero yields `None`.
pub fn normalize_score(score: Score, mover: Color) -> Option<Centipawns> {
    let value = match score {
        Score::Centipawns(cp) => {
            let cp = f64::from(cp);
            if mover == Color::Black { -cp } else { cp }
        }
        Score::Mate(0) => return None,
        Score::Mate(mate) => {
            let white_wins = mate > 0;
            let positive = white_wins == (mover == Color::White);
            if positive { CP_CEILING } else { -CP_CEILING }
        }
    };
    Some(Centipawns::finite(value.clamp(-CP_CEILING, CP_CEILING)))
}

fn win_chance_raw(centipawns: f64) -> f64 {
    50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * centipawns).exp()) - 1.0)
}

/// Converts centipawns into a win chance in `0..=100`.
pub fn calculate_win_chance(centipawns: Centipawns) -> WinChance {
    let raw = win_chance_raw(centipawns.value());
    WinChance(raw.clamp(0.0, 100.0))
}

/// White's win chance for an evaluation from White's point of view.
///
/// Engines report mate zero only for the side that is already mated and to
/// move, which the caller cannot tell from the score: it counts as balanced.
pub fn white_win_chance(score: Score) -> WinChance {
    normalize_score(score, Color::White).map_or(WinChance(50.0), calculate_win_chance)
}

/// Accuracy of a move from the evaluation before and after it.
pub fn calculate_accuracy(previous: Score, next: Score, mover: Color) -> Option<Accuracy> {
    let (prev_cp, next_cp) = normalized_pair(previous, next, mover)?;
    let raw = 103.166_8 * (-0.043_54 * (win_chance_raw(prev_cp) - win_chance_raw(next_cp))).exp()
        - 3.166_9
        + 1.0;
    Some(Accuracy::finite(raw))
}

/// Centipawns lost by a move, never negative.
pub fn calculate_centipawn_loss(previous: Score, next: Score, mover: Color) -> Option<Centipawns> {
    let (prev_cp, next_cp) = normalized_pair(previous, next, mover)?;
    Some(Centipawns::finite((prev_cp - next_cp).max(0.0)))
}

/// Accuracy and centipawn loss of one move.
pub fn rate_move(previous: Score, next: Score, mover: Color) -> Option<MoveRating> {
    Some(MoveRating {
        accuracy: calculate_accuracy(previous, next, mover)?,
        centipawn_loss: calculate_centipawn_loss(previous, next, mover)?,
    })
}

fn normalized_pair(previous: Score, next: Score, mover: Color) -> Option<(f64, f64)> {
    Some((
        normalize_score(previous, mover)?.value(),
        normalize_score(next, mover)?.value(),
    ))
}

/// Arithmetic mean; `None` for an empty slice.
pub fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let sum = values.iter().fold(0.0, |total, value| total + value);
    Some(sum / values.len() as f64)
}

/// Harmonic mean with values below one treated as one; `None` for empty input.
pub fn harmonic_mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let sum = values
        .iter()
        .fold(0.0, |total, value| total + 1.0 / value.max(1.0));
    Some(values.len() as f64 / sum)
}

/// Resolves a score after the move; mate zero needs a checkmate position.
pub(super) fn resolve_score(score: Score, position: Option<&Chess>) -> Option<Score> {
    if score != Score::Mate(0) {
        return Some(score);
    }
    let checkmated = position.filter(|position| position.is_checkmate())?;
    Some(score.resolve_mate_zero(checkmated.turn()))
}
