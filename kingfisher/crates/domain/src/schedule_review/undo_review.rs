//! Rollback, forgetting and retrievability for scheduled review cards.

use super::{
    CardState, ForgetOutcome, ReviewCard, ReviewError, ReviewLog, ReviewRating, Scheduler,
    date_diff_days,
};

impl Scheduler {
    /// Restores the card that preceded a logged review.
    ///
    /// # Errors
    ///
    /// Returns [`ReviewError::ManualRollback`] when the log records a manual
    /// reset instead of a graded review.
    pub fn rollback(&self, card: &ReviewCard, log: &ReviewLog) -> Result<ReviewCard, ReviewError> {
        if log.rating == ReviewRating::Manual {
            return Err(ReviewError::ManualRollback);
        }
        let (due, last_review, lapses) = match log.state {
            CardState::New => (log.due, None, 0),
            CardState::Learning | CardState::Relearning | CardState::Review => {
                let lapses = if log.rating == ReviewRating::Again && log.state == CardState::Review
                {
                    card.lapses.saturating_sub(1)
                } else {
                    card.lapses
                };
                (log.review, Some(log.due), lapses)
            }
        };
        Ok(ReviewCard {
            due,
            stability: log.stability,
            difficulty: log.difficulty,
            elapsed_days: log.last_elapsed_days,
            scheduled_days: log.scheduled_days,
            reps: card.reps.saturating_sub(1),
            lapses,
            state: log.state,
            last_review,
        })
    }

    /// Resets a card to the new state and returns the reset card and log.
    pub fn forget(&self, card: &ReviewCard, now_ms: i64, reset_count: bool) -> ForgetOutcome {
        let elapsed_days = if card.state == CardState::New {
            0
        } else {
            date_diff_days(now_ms, card.last_review.unwrap_or(card.due))
        };
        let log = ReviewLog {
            rating: ReviewRating::Manual,
            state: card.state,
            due: card.due,
            stability: card.stability,
            difficulty: card.difficulty,
            elapsed_days: 0,
            last_elapsed_days: card.elapsed_days,
            scheduled_days: elapsed_days,
            review: now_ms,
        };
        let new_card = ReviewCard {
            due: now_ms,
            stability: 0.0,
            difficulty: 0.0,
            elapsed_days: 0,
            scheduled_days: 0,
            reps: if reset_count { 0 } else { card.reps },
            lapses: if reset_count { 0 } else { card.lapses },
            state: CardState::New,
            last_review: card.last_review,
        };
        ForgetOutcome {
            card: new_card,
            log,
        }
    }

    /// Returns the retrievability percentage for a review card.
    pub fn retrievability(&self, card: &ReviewCard, now_ms: i64) -> Option<f64> {
        if card.state != CardState::Review {
            return None;
        }
        let elapsed = date_diff_days(now_ms, card.last_review.unwrap_or(card.due)).max(0);
        Some(self.forgetting_curve(elapsed as f64, card.stability) * 100.0)
    }
}
