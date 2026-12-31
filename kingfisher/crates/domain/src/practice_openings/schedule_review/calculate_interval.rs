//! Parameter initialization and interval calculations for FSRS.

use super::{DECAY, Days, ReviewCard, ReviewGrade, ReviewParameters, Scheduler, Timestamp};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const MINUTE_MS: i64 = 60 * 1000;

pub(super) fn add_days(now: Timestamp, days: Days) -> Timestamp {
    Timestamp(now.0.saturating_add(days.0.saturating_mul(DAY_MS)))
}

pub(super) fn add_minutes(now: Timestamp, minutes: i64) -> Timestamp {
    Timestamp(now.0.saturating_add(minutes.saturating_mul(MINUTE_MS)))
}

/// Whole elapsed days between `now` and an earlier timestamp.
///
/// A timestamp before `earlier` counts as zero elapsed days.
pub fn date_diff_days(now: Timestamp, earlier: Timestamp) -> Days {
    Days(now.0.saturating_sub(earlier.0).max(0) / DAY_MS)
}

fn round_hundredths(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Fuzz range for an interval of at least two days.
pub fn get_fuzz_range(interval: f64, elapsed_days: Days, maximum_interval: Days) -> (Days, Days) {
    let mut delta = 1.0;
    let ranges = [
        (2.5, 7.0, 0.15),
        (7.0, 20.0, 0.10),
        (20.0, f64::INFINITY, 0.05),
    ];
    for (start, end, factor) in ranges {
        delta += factor * (interval.min(end) - start).max(0.0);
    }
    let interval = interval.min(maximum_interval.0 as f64);
    let mut min_interval = (interval - delta).round().max(2.0);
    let max_interval = (interval + delta).round().min(maximum_interval.0 as f64);
    if interval > elapsed_days.0 as f64 {
        min_interval = min_interval.max(elapsed_days.0 as f64 + 1.0);
    }
    min_interval = min_interval.min(max_interval);
    (Days(min_interval as i64), Days(max_interval as i64))
}

/// Values needed for one recall stability calculation.
pub(super) struct RecallInput {
    pub(super) difficulty: f64,
    pub(super) stability: f64,
    pub(super) retrievability: f64,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new(ReviewParameters::default())
    }
}

impl Scheduler {
    /// Creates a scheduler with the given parameters.
    pub fn new(params: ReviewParameters) -> Self {
        let factor = 0.9_f64.powf(1.0 / DECAY) - 1.0;
        let interval_modifier = (params.request_retention.powf(1.0 / DECAY) - 1.0) / factor;
        Self {
            params,
            interval_modifier,
            factor,
        }
    }

    /// Scheduler configured with fuzzing enabled.
    pub fn app_defaults() -> Self {
        Self::new(ReviewParameters::app_defaults())
    }

    /// Parameters this scheduler was created with.
    pub fn parameters(&self) -> &ReviewParameters {
        &self.params
    }

    pub(super) fn init_stability(&self, grade: ReviewGrade) -> f64 {
        let [w0, w1, w2, w3, ..] = self.params.w;
        match grade {
            ReviewGrade::Again => w0.max(0.1),
            ReviewGrade::Hard => w1.max(0.1),
            ReviewGrade::Good => w2.max(0.1),
            ReviewGrade::Easy => w3.max(0.1),
        }
    }

    pub(super) fn init_difficulty(&self, grade: ReviewGrade) -> f64 {
        let [_, _, _, _, w4, w5, ..] = self.params.w;
        (w4 - (grade.number() - 3.0) * w5).clamp(1.0, 10.0)
    }

    pub(super) fn next_difficulty(&self, difficulty: f64, grade: ReviewGrade) -> f64 {
        let [_, _, _, _, w4, _, w6, w7, ..] = self.params.w;
        let next_difficulty = difficulty - w6 * (grade.number() - 3.0);
        let current = w7 * w4 + (1.0 - w7) * next_difficulty;
        round_hundredths(current).clamp(1.0, 10.0)
    }

    pub(super) fn next_recall_stability(&self, recall: &RecallInput, grade: ReviewGrade) -> f64 {
        let [_, _, _, _, _, _, _, _, w8, w9, w10, _, _, _, _, w15, w16] = self.params.w;
        let hard_penalty = if grade == ReviewGrade::Hard { w15 } else { 1.0 };
        let easy_bonus = if grade == ReviewGrade::Easy { w16 } else { 1.0 };
        recall.stability
            * (1.0
                + w8.exp()
                    * (11.0 - recall.difficulty)
                    * recall.stability.powf(-w9)
                    * (((1.0 - recall.retrievability) * w10).exp() - 1.0)
                    * hard_penalty
                    * easy_bonus)
    }

    pub(super) fn next_forget_stability(
        &self,
        difficulty: f64,
        stability: f64,
        retrievability: f64,
    ) -> f64 {
        let [_, _, _, _, _, _, _, _, _, _, _, w11, w12, w13, w14, ..] = self.params.w;
        round_hundredths(
            w11 * difficulty.powf(-w12)
                * ((stability + 1.0).powf(w13) - 1.0)
                * ((1.0 - retrievability) * w14).exp(),
        )
    }

    pub(super) fn forgetting_curve(&self, elapsed_days: f64, stability: f64) -> f64 {
        (1.0 + self.factor * elapsed_days / stability).powf(DECAY)
    }

    pub(super) fn next_interval(&self, stability: f64, review: &ReviewContext<'_>) -> Days {
        let interval = (stability * self.interval_modifier)
            .round()
            .max(1.0)
            .min(self.params.maximum_interval.0 as f64) as i64;
        self.apply_fuzz(Days(interval), review)
    }

    fn apply_fuzz(&self, interval: Days, review: &ReviewContext<'_>) -> Days {
        if !self.params.enable_fuzz || interval.0 < 3 {
            return interval;
        }
        let fraction = fuzz_fraction(review.card, review.review_number);
        let (min, max) = get_fuzz_range(
            interval.0 as f64,
            review.elapsed,
            self.params.maximum_interval,
        );
        let span = max.0.saturating_sub(min.0).saturating_add(1);
        let offset = (fraction * span as f64).floor() as i64;
        Days(min.0 + offset.min(span.saturating_sub(1)))
    }
}

/// Context for choosing a fuzzed interval.
pub(super) struct ReviewContext<'a> {
    pub(super) card: &'a ReviewCard,
    pub(super) review_number: u32,
    pub(super) elapsed: Days,
}

fn fuzz_fraction(card: &ReviewCard, review_number: u32) -> f64 {
    let mut hash = card.due.0 as u64;
    hash ^= u64::from(review_number).rotate_left(32);
    hash ^= u64::from(card.reps).rotate_left(17);
    hash ^= card.stability.to_bits().rotate_left(41);
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^= hash >> 31;
    (hash >> 11) as f64 / 9_007_199_254_740_992.0
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::practice_openings::schedule_review::{CardState, Days, new_card};

    #[test]
    fn fuzz_fraction_is_a_stable_hash_of_card_and_review_count() {
        let new = new_card(Timestamp(1_768_478_400_000));
        assert!((fuzz_fraction(&new, 1) - 0.916_533_073_974_460_9).abs() < 1e-15);
        let card = ReviewCard {
            due: Timestamp(1_768_478_400_000),
            stability: 10.0,
            difficulty: 5.0,
            elapsed_days: Days(0),
            scheduled_days: Days(0),
            reps: 2,
            lapses: 0,
            state: CardState::Review,
            last_review: None,
        };
        assert!((fuzz_fraction(&card, 3) - 0.027_694_321_651_303_59).abs() < 1e-15);
    }

    #[test]
    fn app_defaults_enables_fuzzing() {
        assert!(!ReviewParameters::default().enable_fuzz);
        assert!(ReviewParameters::app_defaults().enable_fuzz);
        assert!(Scheduler::app_defaults().parameters().enable_fuzz);
    }

    #[test]
    fn fuzzing_is_skipped_when_disabled_or_short() {
        let card = new_card(Timestamp(0));
        let frame = ReviewContext {
            card: &card,
            review_number: 1,
            elapsed: Days(0),
        };
        let plain = Scheduler::new(ReviewParameters::default());
        assert_eq!(plain.apply_fuzz(Days(10), &frame), Days(10));
        let fuzzed = Scheduler::new(ReviewParameters::app_defaults());
        assert_eq!(fuzzed.apply_fuzz(Days(2), &frame), Days(2));
        assert!(fuzzed.apply_fuzz(Days(3), &frame).0 >= 2);
    }

    #[test]
    fn fuzzing_stays_inside_the_fuzz_range() {
        let scheduler = Scheduler::new(ReviewParameters::app_defaults());
        let card = ReviewCard {
            due: Timestamp(1_768_478_400_000),
            stability: 10.0,
            difficulty: 5.0,
            elapsed_days: Days(0),
            scheduled_days: Days(0),
            reps: 2,
            lapses: 0,
            state: CardState::Review,
            last_review: Some(Timestamp(1_768_478_400_000)),
        };
        for interval in 3..500 {
            let (min, max) = get_fuzz_range(
                interval as f64,
                Days(0),
                scheduler.parameters().maximum_interval,
            );
            for review in 0..16u32 {
                let frame = ReviewContext {
                    card: &card,
                    review_number: review,
                    elapsed: Days(0),
                };
                let result = scheduler.apply_fuzz(Days(interval), &frame);
                assert!((min.0..=max.0).contains(&result.0));
                assert!(result.0 >= min.0 && result.0 <= max.0);
            }
        }
    }

    proptest! {
        #[test]
        fn fuzz_results_are_always_in_range(
            interval in 3i64..1_000,
            elapsed in 0i64..1_000,
            review in 0u32..1_000,
        ) {
            let scheduler = Scheduler::new(ReviewParameters::app_defaults());
            let card = new_card(Timestamp(1_768_478_400_000));
            let (min, max) = get_fuzz_range(interval as f64, Days(elapsed), scheduler.parameters().maximum_interval);
            let frame = ReviewContext { card: &card, review_number: review, elapsed: Days(elapsed) };
            let result = scheduler.apply_fuzz(Days(interval), &frame);
            prop_assert!(result.0 >= min.0);
            prop_assert!(result.0 <= max.0);
        }
    }
}
