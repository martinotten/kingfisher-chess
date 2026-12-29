//! Scheduling a card review into the four possible grade outcomes.

use super::{
    CardState, ReviewCard, ReviewChoices, ReviewGrade, ReviewItem, ReviewLog, ReviewRating,
    Scheduler,
    calculate_interval::{RecallInput, date_scheduler},
};

struct StepContext<'a> {
    now_ms: i64,
    seed: &'a str,
    elapsed: i64,
}

#[derive(Debug, Clone)]
pub(super) struct SchedulingCard {
    again: ReviewCard,
    hard: ReviewCard,
    good: ReviewCard,
    easy: ReviewCard,
    last_review: i64,
    last_elapsed_days: i64,
}

impl SchedulingCard {
    fn new(card: &ReviewCard, now_ms: i64) -> Self {
        let last_review = card.last_review.unwrap_or(card.due);
        let last_elapsed_days = card.elapsed_days;
        let mut base = card.clone();
        base.elapsed_days = if base.state == CardState::New {
            0
        } else {
            super::date_diff_days(now_ms, last_review)
        };
        base.last_review = Some(now_ms);
        base.reps += 1;
        Self {
            again: base.clone(),
            hard: base.clone(),
            good: base.clone(),
            easy: base,
            last_review,
            last_elapsed_days,
        }
    }

    fn update_state(&mut self, state: CardState) {
        match state {
            CardState::New => {
                self.again.state = CardState::Learning;
                self.hard.state = CardState::Learning;
                self.good.state = CardState::Learning;
                self.easy.state = CardState::Review;
            }
            CardState::Learning | CardState::Relearning => {
                self.again.state = state;
                self.hard.state = state;
                self.good.state = CardState::Review;
                self.easy.state = CardState::Review;
            }
            CardState::Review => {
                self.again.state = CardState::Relearning;
                self.hard.state = CardState::Review;
                self.good.state = CardState::Review;
                self.easy.state = CardState::Review;
                self.again.lapses += 1;
            }
        }
    }

    fn schedule(&mut self, now_ms: i64, intervals: [i64; 3]) {
        let [hard_interval, good_interval, easy_interval] = intervals;
        self.again.scheduled_days = 0;
        self.hard.scheduled_days = hard_interval;
        self.good.scheduled_days = good_interval;
        self.easy.scheduled_days = easy_interval;
        self.again.due = date_scheduler(now_ms, 5, false);
        self.hard.due = if hard_interval > 0 {
            date_scheduler(now_ms, hard_interval, true)
        } else {
            date_scheduler(now_ms, 10, false)
        };
        self.good.due = date_scheduler(now_ms, good_interval, true);
        self.easy.due = date_scheduler(now_ms, easy_interval, true);
    }

    fn record_log(&self, source: &ReviewCard, elapsed: i64, now_ms: i64) -> ReviewChoices {
        let make = |rating: ReviewRating| ReviewLog {
            rating,
            state: source.state,
            due: self.last_review,
            stability: source.stability,
            difficulty: source.difficulty,
            elapsed_days: elapsed,
            last_elapsed_days: self.last_elapsed_days,
            scheduled_days: source.scheduled_days,
            review: now_ms,
        };
        let item = |card: &ReviewCard, rating: ReviewRating| ReviewItem {
            card: card.clone(),
            log: make(rating),
        };
        ReviewChoices {
            again: item(&self.again, ReviewRating::Again),
            hard: item(&self.hard, ReviewRating::Hard),
            good: item(&self.good, ReviewRating::Good),
            easy: item(&self.easy, ReviewRating::Easy),
        }
    }
}

impl Scheduler {
    /// Computes all four grade outcomes for reviewing `card` at `now_ms`.
    pub fn schedule(&self, card: &ReviewCard, now_ms: i64) -> ReviewChoices {
        let mut scheduling = SchedulingCard::new(card, now_ms);
        scheduling.update_state(card.state);
        let elapsed = if card.state == CardState::New {
            0
        } else {
            super::date_diff_days(now_ms, card.last_review.unwrap_or(card.due))
        };
        let seed = format!("{now_ms}{}", card.reps + 1);
        let context = StepContext {
            now_ms,
            seed: &seed,
            elapsed,
        };
        match card.state {
            CardState::New => self.schedule_new(&mut scheduling, &context),
            CardState::Learning | CardState::Relearning => {
                self.schedule_learning(&mut scheduling, &context);
            }
            CardState::Review => {
                self.schedule_review(&mut scheduling, card, &context);
            }
        }
        scheduling.record_log(card, elapsed, now_ms)
    }

    /// Schedules one grade only.
    pub fn schedule_grade(&self, card: &ReviewCard, now_ms: i64, grade: ReviewGrade) -> ReviewItem {
        self.schedule(card, now_ms).get(grade).clone()
    }

    fn schedule_new(&self, scheduling: &mut SchedulingCard, context: &StepContext<'_>) {
        let now_ms = context.now_ms;
        self.init_ds(scheduling);
        scheduling.again.due = date_scheduler(now_ms, 1, false);
        scheduling.hard.due = date_scheduler(now_ms, 5, false);
        scheduling.good.due = date_scheduler(now_ms, 10, false);
        let easy_interval =
            self.next_interval(scheduling.easy.stability, context.elapsed, context.seed);
        scheduling.easy.scheduled_days = easy_interval;
        scheduling.easy.due = date_scheduler(now_ms, easy_interval, true);
    }

    fn schedule_learning(&self, scheduling: &mut SchedulingCard, context: &StepContext<'_>) {
        let hard_interval = 0;
        let good_interval =
            self.next_interval(scheduling.good.stability, context.elapsed, context.seed);
        let easy_interval = self
            .next_interval(scheduling.easy.stability, context.elapsed, context.seed)
            .max(good_interval + 1);
        scheduling.schedule(
            context.now_ms,
            [hard_interval, good_interval, easy_interval],
        );
    }

    fn schedule_review(
        &self,
        scheduling: &mut SchedulingCard,
        card: &ReviewCard,
        context: &StepContext<'_>,
    ) {
        let retrievability = self.forgetting_curve(context.elapsed as f64, card.stability);
        self.next_ds(scheduling, card, retrievability);
        let hard_interval =
            self.next_interval(scheduling.hard.stability, context.elapsed, context.seed);
        let good_interval =
            self.next_interval(scheduling.good.stability, context.elapsed, context.seed);
        let hard_interval = hard_interval.min(good_interval);
        let good_interval = good_interval.max(hard_interval + 1);
        let easy_interval = self
            .next_interval(scheduling.easy.stability, context.elapsed, context.seed)
            .max(good_interval + 1);
        scheduling.schedule(
            context.now_ms,
            [hard_interval, good_interval, easy_interval],
        );
    }

    fn init_ds(&self, card: &mut SchedulingCard) {
        card.again.difficulty = self.init_difficulty(ReviewGrade::Again);
        card.again.stability = self.init_stability(ReviewGrade::Again);
        card.hard.difficulty = self.init_difficulty(ReviewGrade::Hard);
        card.hard.stability = self.init_stability(ReviewGrade::Hard);
        card.good.difficulty = self.init_difficulty(ReviewGrade::Good);
        card.good.stability = self.init_stability(ReviewGrade::Good);
        card.easy.difficulty = self.init_difficulty(ReviewGrade::Easy);
        card.easy.stability = self.init_stability(ReviewGrade::Easy);
    }

    fn next_ds(&self, card: &mut SchedulingCard, source: &ReviewCard, retrievability: f64) {
        let recall = RecallInput {
            difficulty: source.difficulty,
            stability: source.stability,
            retrievability,
        };
        card.again.difficulty = self.next_difficulty(source.difficulty, ReviewGrade::Again);
        card.again.stability =
            self.next_forget_stability(source.difficulty, source.stability, retrievability);
        let hard = self.next_recall_stability(&recall, ReviewGrade::Hard);
        let good = self.next_recall_stability(&recall, ReviewGrade::Good);
        let easy = self.next_recall_stability(&recall, ReviewGrade::Easy);
        card.hard.difficulty = self.next_difficulty(source.difficulty, ReviewGrade::Hard);
        card.hard.stability = hard;
        card.good.difficulty = self.next_difficulty(source.difficulty, ReviewGrade::Good);
        card.good.stability = good;
        card.easy.difficulty = self.next_difficulty(source.difficulty, ReviewGrade::Easy);
        card.easy.stability = easy;
    }
}
