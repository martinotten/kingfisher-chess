//! Parameter initialization and interval calculations for FSRS.

use super::generate_random::SeedRandom;
use super::{DECAY, ReviewGrade, ReviewParameters, Scheduler};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// JavaScript `Math.round`: nearest integer, ties toward positive infinity.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// JavaScript `Number(value.toFixed(2))` for positive values.
fn js_to_fixed_2(value: f64) -> f64 {
    (value * 100.0 + 0.5).floor() / 100.0
}

/// Adds days or minutes to a timestamp.
pub fn date_scheduler(now_ms: i64, amount: i64, is_days: bool) -> i64 {
    if is_days {
        now_ms + amount * DAY_MS
    } else {
        now_ms + amount * 60_000
    }
}

/// Whole elapsed days between `now_ms` and an earlier timestamp.
pub fn date_diff_days(now_ms: i64, previous_ms: i64) -> i64 {
    ((now_ms - previous_ms) as f64 / DAY_MS as f64).floor() as i64
}

/// Fuzz range used for intervals of at least 2.5 days.
pub fn get_fuzz_range(interval: f64, elapsed_days: f64, maximum_interval: i64) -> (i64, i64) {
    let mut delta = 1.0;
    let ranges = [
        (2.5, 7.0, 0.15),
        (7.0, 20.0, 0.10),
        (20.0, f64::INFINITY, 0.05),
    ];
    for (start, end, factor) in ranges {
        delta += factor * (interval.min(end) - start).max(0.0);
    }
    let interval = interval.min(maximum_interval as f64);
    let mut min_interval = js_round(interval - delta).max(2.0);
    let max_interval_rounded = js_round(interval + delta).min(maximum_interval as f64);
    if interval > elapsed_days {
        min_interval = min_interval.max(elapsed_days + 1.0);
    }
    min_interval = min_interval.min(max_interval_rounded);
    (min_interval as i64, max_interval_rounded as i64)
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
        js_to_fixed_2(current).clamp(1.0, 10.0)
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
        js_to_fixed_2(
            w11 * difficulty.powf(-w12)
                * ((stability + 1.0).powf(w13) - 1.0)
                * ((1.0 - retrievability) * w14).exp(),
        )
    }

    pub(super) fn forgetting_curve(&self, elapsed_days: f64, stability: f64) -> f64 {
        (1.0 + self.factor * elapsed_days / stability).powf(DECAY)
    }

    pub(super) fn next_interval(&self, stability: f64, elapsed_days: i64, seed: &str) -> i64 {
        let interval = js_round(stability * self.interval_modifier)
            .max(1.0)
            .min(self.params.maximum_interval as f64) as i64;
        self.apply_fuzz(interval, elapsed_days as f64, seed)
    }

    fn apply_fuzz(&self, interval: i64, elapsed_days: f64, seed: &str) -> i64 {
        if !self.params.enable_fuzz || interval <= 2 {
            return interval;
        }
        let random = SeedRandom::new(seed).next_f64();
        let (min_ivl, max_ivl) =
            get_fuzz_range(interval as f64, elapsed_days, self.params.maximum_interval);
        (random * (max_ivl - min_ivl + 1) as f64 + min_ivl as f64).floor() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::{ReviewParameters, Scheduler};

    #[test]
    fn fuzzing_leaves_short_intervals_alone_and_scales_long_ones() {
        let scheduler = Scheduler::new(ReviewParameters::app_defaults());
        assert_eq!(scheduler.apply_fuzz(2, 0.0, "abc"), 2);
        assert_eq!(scheduler.apply_fuzz(3, 0.0, "abc"), 4);
        assert_eq!(scheduler.apply_fuzz(1, 0.0, "abc"), 1);
    }
}
