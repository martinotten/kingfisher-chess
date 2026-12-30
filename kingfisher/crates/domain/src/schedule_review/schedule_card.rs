//! Scheduling a card review into the four possible grade outcomes.

use super::calculate_interval::{RecallInput, ReviewContext, add_days, add_minutes};
use super::{
    CardState, Days, ReviewCard, ReviewChoices, ReviewGrade, ReviewItem, ReviewLog, Scheduler,
    Timestamp,
};

struct StepContext<'a> {
    now: Timestamp,
    review: ReviewContext<'a>,
}

#[derive(Debug, Clone)]
pub(super) struct SchedulingCard {
    again: ReviewCard,
    hard: ReviewCard,
    good: ReviewCard,
    easy: ReviewCard,
    last_review: Timestamp,
    last_elapsed_days: Days,
}

impl SchedulingCard {
    fn new(card: &ReviewCard, now: Timestamp) -> Self {
        let last_review = card.last_review.unwrap_or(card.due);
        let last_elapsed_days = card.elapsed_days;
        let mut base = card.clone();
        base.elapsed_days = if base.state == CardState::New {
            Days(0)
        } else {
            super::date_diff_days(now, last_review)
        };
        base.last_review = Some(now);
        base.reps = base.reps.saturating_add(1);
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
                self.again.lapses = self.again.lapses.saturating_add(1);
            }
        }
    }

    fn schedule(&mut self, now: Timestamp, intervals: [Days; 3]) {
        let [hard_interval, good_interval, easy_interval] = intervals;
        self.again.scheduled_days = Days(0);
        self.hard.scheduled_days = hard_interval;
        self.good.scheduled_days = good_interval;
        self.easy.scheduled_days = easy_interval;
        self.again.due = add_minutes(now, 5);
        self.hard.due = if hard_interval.0 > 0 {
            add_days(now, hard_interval)
        } else {
            add_minutes(now, 10)
        };
        self.good.due = add_days(now, good_interval);
        self.easy.due = add_days(now, easy_interval);
    }

    fn record_log(&self, source: &ReviewCard, context: &StepContext<'_>) -> ReviewChoices {
        let make = |rating: ReviewGrade| ReviewLog {
            rating,
            state: source.state,
            due: self.last_review,
            stability: source.stability,
            difficulty: source.difficulty,
            elapsed_days: context.review.elapsed,
            last_elapsed_days: self.last_elapsed_days,
            scheduled_days: source.scheduled_days,
            review: context.now,
        };
        let item = |card: &ReviewCard, rating: ReviewGrade| ReviewItem {
            card: card.clone(),
            log: make(rating),
        };
        ReviewChoices {
            again: item(&self.again, ReviewGrade::Again),
            hard: item(&self.hard, ReviewGrade::Hard),
            good: item(&self.good, ReviewGrade::Good),
            easy: item(&self.easy, ReviewGrade::Easy),
        }
    }
}

impl Scheduler {
    /// Computes all four grade outcomes for reviewing `card` at `now`.
    pub fn schedule(&self, card: &ReviewCard, now: Timestamp) -> ReviewChoices {
        let mut scheduling = SchedulingCard::new(card, now);
        scheduling.update_state(card.state);
        let elapsed = if card.state == CardState::New {
            Days(0)
        } else {
            super::date_diff_days(now, card.last_review.unwrap_or(card.due))
        };
        let context = StepContext {
            now,
            review: ReviewContext {
                card,
                review_number: card.reps.saturating_add(1),
                elapsed,
            },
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
        scheduling.record_log(card, &context)
    }

    /// Schedules one grade only.
    pub fn schedule_grade(
        &self,
        card: &ReviewCard,
        now: Timestamp,
        grade: ReviewGrade,
    ) -> ReviewItem {
        self.schedule(card, now).get(grade).clone()
    }

    fn schedule_new(&self, scheduling: &mut SchedulingCard, context: &StepContext<'_>) {
        self.init_ds(scheduling);
        scheduling.again.due = add_minutes(context.now, 1);
        scheduling.hard.due = add_minutes(context.now, 5);
        scheduling.good.due = add_minutes(context.now, 10);
        let easy_interval = self.next_interval(scheduling.easy.stability, &context.review);
        scheduling.easy.scheduled_days = easy_interval;
        scheduling.easy.due = add_days(context.now, easy_interval);
    }

    fn schedule_learning(&self, scheduling: &mut SchedulingCard, context: &StepContext<'_>) {
        let hard_interval = Days(0);
        let good_interval = self.next_interval(scheduling.good.stability, &context.review);
        let easy_interval = Days(
            self.next_interval(scheduling.easy.stability, &context.review)
                .0
                .max(good_interval.0 + 1),
        );
        scheduling.schedule(context.now, [hard_interval, good_interval, easy_interval]);
    }

    fn schedule_review(
        &self,
        scheduling: &mut SchedulingCard,
        card: &ReviewCard,
        context: &StepContext<'_>,
    ) {
        let retrievability = self.forgetting_curve(context.review.elapsed.0 as f64, card.stability);
        self.next_ds(scheduling, card, retrievability);
        let hard = self.next_interval(scheduling.hard.stability, &context.review);
        let good = self.next_interval(scheduling.good.stability, &context.review);
        let hard_interval = Days(hard.0.min(good.0));
        let good_interval = Days(good.0.max(hard_interval.0 + 1));
        let easy_interval = Days(
            self.next_interval(scheduling.easy.stability, &context.review)
                .0
                .max(good_interval.0 + 1),
        );
        scheduling.schedule(context.now, [hard_interval, good_interval, easy_interval]);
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
