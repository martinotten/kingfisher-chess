//! Per-repertoire progress, review scheduling and statistics.

use std::collections::{BTreeMap, BTreeSet};

use kingfisher_domain::schedule_review::{
    CardState, ReviewCard, ReviewGrade, ReviewItem, Scheduler, Timestamp, new_card,
};
use serde::{Deserialize, Serialize};

use super::error::PracticeError;
use super::read_repertoire::{Card, PositionKey, Repertoire};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Maximum number of new cards introduced on one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DailyLimit(pub usize);

impl Default for DailyLimit {
    fn default() -> Self {
        Self(20)
    }
}

/// Scheduling data and answer statistics of one card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardProgress {
    /// FSRS review state of the card.
    pub review: ReviewCard,
    /// Number of wrong answers recorded for this card.
    pub mistakes: u32,
    /// Number of reviews recorded for this card.
    pub reviews: u32,
}

/// Number of new cards introduced on one UTC day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyNewCount {
    /// Day number since the Unix epoch.
    pub day: i64,
    /// New cards introduced that day.
    pub count: u32,
}

impl Default for DailyNewCount {
    fn default() -> Self {
        Self {
            day: i64::MIN,
            count: 0,
        }
    }
}

/// Everything stored for one repertoire: card progress and today's new count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RepertoireProgress {
    /// Progress by card position key.
    pub cards: BTreeMap<PositionKey, CardProgress>,
    /// New-card count for the current day.
    pub daily: DailyNewCount,
}

/// One line that has been answered wrongly or forgotten.
#[derive(Clone, Debug, PartialEq)]
pub struct DifficultLine {
    /// Position of the difficult card.
    pub card: PositionKey,
    /// SAN moves from a repertoire root to the card position.
    pub line: Vec<String>,
    /// Number of wrong answers.
    pub mistakes: u32,
    /// Number of lapses recorded by the scheduler.
    pub lapses: u32,
    /// Scheduler difficulty between 1 and 10 for learned cards.
    pub difficulty: f64,
}

/// Statistics of one repertoire at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct PracticeStats {
    /// Number of cards in the repertoire.
    pub total: usize,
    /// Learned cards due at or before `now`.
    pub due_today: usize,
    /// Cards reviewed at least once.
    pub learned: usize,
    /// New cards that may still be introduced today.
    pub new_available: usize,
    /// Earliest due time of a learned card due after `now`.
    pub next_due: Option<Timestamp>,
    /// Lines with wrong answers or lapses, hardest first.
    pub difficult_lines: Vec<DifficultLine>,
}

/// UTC day number of a timestamp.
pub fn day_of(now: Timestamp) -> i64 {
    now.0.div_euclid(DAY_MS)
}

impl RepertoireProgress {
    /// Empty progress before any card was seen.
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_day(&mut self, now: Timestamp) {
        let day = day_of(now);
        if self.daily.day != day {
            self.daily = DailyNewCount { day, count: 0 };
        }
    }

    /// Keeps unchanged cards, drops removed cards and adds new cards due now.
    pub fn sync(&mut self, cards: &[Card], now: Timestamp) {
        self.ensure_day(now);
        let mut missing: Vec<&Card> = Vec::new();
        let mut existing = 0_usize;
        for card in cards {
            if self.cards.contains_key(&card.key) {
                existing += 1;
            } else {
                missing.push(card);
            }
        }
        if existing != self.cards.len() {
            let current: BTreeSet<&PositionKey> = cards.iter().map(|card| &card.key).collect();
            self.cards.retain(|key, _| current.contains(key));
        }
        for card in missing {
            self.cards.insert(
                card.key.clone(),
                CardProgress {
                    review: new_card(now),
                    mistakes: 0,
                    reviews: 0,
                },
            );
        }
    }

    /// Looks up a card's stored progress.
    pub fn card(&self, key: &PositionKey) -> Option<&CardProgress> {
        self.cards.get(key)
    }

    /// Records one grade through the FSRS scheduler.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError::UnknownCard`] when the key is not in progress.
    pub fn record_review(
        &mut self,
        key: &PositionKey,
        grade: ReviewGrade,
        now: Timestamp,
    ) -> Result<ReviewItem, PracticeError> {
        self.ensure_day(now);
        let entry = self.cards.get_mut(key).ok_or(PracticeError::UnknownCard)?;
        let was_new = entry.review.state == CardState::New;
        let item = Scheduler::app_defaults().schedule_grade(&entry.review, now, grade);
        entry.review = item.card.clone();
        entry.reviews = entry.reviews.saturating_add(1);
        if grade == ReviewGrade::Again {
            entry.mistakes = entry.mistakes.saturating_add(1);
        }
        if was_new {
            self.daily.count = self.daily.count.saturating_add(1);
        }
        Ok(item)
    }

    /// Number of new cards introduced on `now`'s UTC day.
    pub fn new_cards_today(&self, now: Timestamp) -> u32 {
        if self.daily.day == day_of(now) {
            self.daily.count
        } else {
            0
        }
    }

    /// Computes repertoire statistics at `now`.
    pub fn stats(
        &self,
        repertoire: &Repertoire,
        now: Timestamp,
        daily_limit: DailyLimit,
    ) -> PracticeStats {
        let used = self.new_cards_today(now);
        let remaining_today = daily_limit.0.saturating_sub(used as usize);
        let mut due_today = 0;
        let mut learned = 0;
        let mut new_cards = 0;
        let mut next_due: Option<Timestamp> = None;
        for card in repertoire.cards() {
            let Some(progress) = self.cards.get(&card.key) else {
                new_cards += 1;
                continue;
            };
            let review = &progress.review;
            if is_new(review) {
                new_cards += 1;
                continue;
            }
            learned += 1;
            if review.due <= now {
                due_today += 1;
            } else if next_due.is_none_or(|earliest| review.due < earliest) {
                next_due = Some(review.due);
            }
        }
        let difficult_lines = self.collect_difficult(repertoire);
        PracticeStats {
            total: repertoire.cards().len(),
            due_today,
            learned,
            new_available: new_cards.min(remaining_today),
            next_due,
            difficult_lines,
        }
    }

    fn collect_difficult(&self, repertoire: &Repertoire) -> Vec<DifficultLine> {
        let mut lines: Vec<DifficultLine> = repertoire
            .cards()
            .iter()
            .filter_map(|card| {
                let progress = self.cards.get(&card.key)?;
                (progress.mistakes > 0 || progress.review.lapses > 0).then(|| DifficultLine {
                    card: card.key.clone(),
                    line: repertoire.line_san(&card.key),
                    mistakes: progress.mistakes,
                    lapses: progress.review.lapses,
                    difficulty: progress.review.difficulty,
                })
            })
            .collect();
        lines.sort_by(|left, right| {
            right
                .mistakes
                .cmp(&left.mistakes)
                .then_with(|| right.lapses.cmp(&left.lapses))
                .then_with(|| {
                    right
                        .difficulty
                        .partial_cmp(&left.difficulty)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| left.card.cmp(&right.card))
        });
        lines
    }
}

/// Whether a card has never been reviewed.
pub fn is_new(card: &ReviewCard) -> bool {
    card.state == CardState::New && card.reps == 0
}

/// Whether a card is due at `now`.
pub fn is_due(card: &ReviewCard, now: Timestamp) -> bool {
    !is_new(card) && card.due <= now
}
