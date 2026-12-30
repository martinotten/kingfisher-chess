//! Progressive rating window after a result and stepwise widening.

use super::describe_filter::RatingRange;
use super::describe_puzzle::Rating;
use super::describe_session::PuzzleOutcome;

/// Largest accepted rating.
const MAX_RATING: u16 = 4000;
/// Width added on each side when a progressive window has no match.
const WIDEN_STEP: u16 = 50;

/// The next progressive range for one result.
///
/// | Result | Next range |
/// | --- | --- |
/// | Solved | `[rating + 50, rating + 100]` |
/// | SolvedWithHelp | current range unchanged |
/// | Failed | `[rating - 100, rating - 50]` |
///
/// Values are clamped to `0..=4000`. `None` means the range stays as it is.
pub(crate) fn next_range(
    current: RatingRange,
    rating: Rating,
    outcome: PuzzleOutcome,
) -> Option<RatingRange> {
    let value = rating.value();
    let (min, max) = match outcome {
        PuzzleOutcome::Solved => (
            value.saturating_add(50).min(MAX_RATING),
            value.saturating_add(100).min(MAX_RATING),
        ),
        PuzzleOutcome::SolvedWithHelp => return None,
        PuzzleOutcome::Failed => (
            value.saturating_sub(100),
            value.saturating_sub(50).min(MAX_RATING),
        ),
    };
    let next = RatingRange {
        min: Rating::new(min.min(max)),
        max: Rating::new(max.max(min)),
    };
    (next != current).then_some(next)
}

/// Expands a range by the step on both sides, or `None` when already full.
pub(crate) fn widen(range: RatingRange) -> Option<RatingRange> {
    if range.min.value() == 0 && range.max.value() == MAX_RATING {
        return None;
    }
    let min = range.min.value().saturating_sub(WIDEN_STEP);
    let max = range.max.value().saturating_add(WIDEN_STEP).min(MAX_RATING);
    Some(RatingRange {
        min: Rating::new(min),
        max: Rating::new(max),
    })
}
