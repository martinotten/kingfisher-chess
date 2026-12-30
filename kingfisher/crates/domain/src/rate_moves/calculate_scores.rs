//! Score normalisation, win chance, accuracy and centipawn loss.

use shakmaty::{Chess, Color, Position};

/// A score in hundredths of a pawn.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Centipawns(pub f64);

impl Centipawns {
    /// Numeric centipawn value.
    pub fn value(self) -> f64 {
        self.0
    }
}

/// An evaluation from White's point of view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Eval {
    /// Centipawn score.
    Centipawns(Centipawns),
    /// Mate in this many moves; negative when White is mated.
    Mate(i32),
}

/// Win probability in the closed interval `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct WinChance(f64);

impl WinChance {
    /// Numeric percentage.
    pub fn value(self) -> f64 {
        self.0
    }
}

/// Move accuracy in the closed interval `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Accuracy(f64);

impl Accuracy {
    /// Clamps a percentage into `0..=100` and preserves NaN.
    pub fn from_percent(value: f64) -> Self {
        Self(clamp(value, 0.0, 100.0))
    }

    /// Numeric percentage.
    pub fn value(self) -> f64 {
        self.0
    }

    pub(super) fn from_raw(value: f64) -> Self {
        Self(value)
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
pub const INITIAL_EVAL: Eval = Eval::Centipawns(Centipawns(15.0));

const CP_CEILING: f64 = 1_000.0;

/// Converts a mover-perspective score into clamped centipawns.
///
/// Mate scores are pinned to +/-1000; mate zero stays zero. NaN is preserved.
pub fn normalize_score(score: Eval, mover: Color) -> Centipawns {
    let mut cp = match score {
        Eval::Centipawns(cp) => cp.0,
        Eval::Mate(mate) => mate as f64,
    };
    if mover == Color::Black {
        cp = -cp;
    }
    if matches!(score, Eval::Mate(_)) {
        cp = CP_CEILING * sign(cp);
    }
    Centipawns(clamp(cp, -CP_CEILING, CP_CEILING))
}

fn sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() {
        f64::NAN
    } else {
        value.max(min).min(max)
    }
}

fn win_chance_raw(centipawns: f64) -> f64 {
    50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * centipawns).exp()) - 1.0)
}

/// Converts centipawns into a win chance in `0..=100`.
pub fn calculate_win_chance(centipawns: Centipawns) -> WinChance {
    WinChance(clamp(win_chance_raw(centipawns.0), 0.0, 100.0))
}

/// Accuracy of a move from the evaluation before and after it.
pub fn calculate_accuracy(previous: Eval, next: Eval, mover: Color) -> Accuracy {
    let (prev_cp, next_cp) = normalized_pair(previous, next, mover);
    let raw = 103.166_8 * (-0.043_54 * (win_chance_raw(prev_cp) - win_chance_raw(next_cp))).exp()
        - 3.166_9
        + 1.0;
    Accuracy(clamp(raw, 0.0, 100.0))
}

/// Centipawns lost by a move, never negative.
pub fn calculate_centipawn_loss(previous: Eval, next: Eval, mover: Color) -> Centipawns {
    let (prev_cp, next_cp) = normalized_pair(previous, next, mover);
    Centipawns((prev_cp - next_cp).max(0.0))
}

/// Accuracy and centipawn loss of one move.
pub fn rate_move(previous: Eval, next: Eval, mover: Color) -> MoveRating {
    MoveRating {
        accuracy: calculate_accuracy(previous, next, mover),
        centipawn_loss: calculate_centipawn_loss(previous, next, mover),
    }
}

fn normalized_pair(previous: Eval, next: Eval, mover: Color) -> (f64, f64) {
    (
        normalize_score(previous, mover).0,
        normalize_score(next, mover).0,
    )
}

/// Arithmetic mean; NaN for an empty slice.
pub fn mean(values: &[f64]) -> f64 {
    let sum = values.iter().fold(0.0, |total, value| total + value);
    sum / values.len() as f64
}

/// Harmonic mean with values below one treated as one; NaN for an empty slice.
pub fn harmonic_mean(values: &[f64]) -> f64 {
    let sum = values.iter().fold(0.0, |total, value| {
        let denominator = if value.is_nan() {
            f64::NAN
        } else {
            value.max(1.0)
        };
        total + 1.0 / denominator
    });
    values.len() as f64 / sum
}

/// Resolves a mate-zero score using a checkmate position.
pub(super) fn resolve_score(score: Eval, position: Option<&Chess>) -> Eval {
    if score != Eval::Mate(0) {
        return score;
    }
    match position {
        Some(position) if position.is_checkmate() => {
            Eval::Mate(if position.turn() == Color::White {
                -1
            } else {
                1
            })
        }
        _ => score,
    }
}
