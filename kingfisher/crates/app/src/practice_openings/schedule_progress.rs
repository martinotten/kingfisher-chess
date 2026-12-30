//! Per-repertoire progress, review scheduling and statistics.

use std::collections::{BTreeMap, BTreeSet};

use kingfisher_domain::schedule_review::{
    CardState, ReviewCard, ReviewGrade, ReviewItem, Scheduler, Timestamp, new_card,
};
use serde::{Deserialize, Serialize};

use super::error::PracticeError;
use super::read_repertoire::{Card, PositionKey, Repertoire};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const MINUTES_MS: i64 = 60 * 1000;
const MAX_OFFSET_MINUTES: i32 = 14 * 60;

/// Maximum number of new cards introduced on one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DailyLimit(pub usize);

impl Default for DailyLimit {
    fn default() -> Self {
        Self(20)
    }
}

/// Offset of local time from UTC in minutes east of UTC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UtcOffset(i32);

impl UtcOffset {
    /// UTC without any offset.
    pub const fn utc() -> Self {
        Self(0)
    }

    /// Builds an offset between -14:00 and +14:00.
    pub fn from_minutes(minutes: i32) -> Option<Self> {
        (-MAX_OFFSET_MINUTES..=MAX_OFFSET_MINUTES)
            .contains(&minutes)
            .then_some(Self(minutes))
    }

    /// Offset in minutes east of UTC.
    pub const fn minutes(self) -> i32 {
        self.0
    }
}

/// A timestamp together with the person's UTC offset for local day boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PracticeTime {
    /// Timestamp in Unix milliseconds.
    pub now: Timestamp,
    /// Local UTC offset used to cut days at local midnight.
    pub offset: UtcOffset,
}

impl From<Timestamp> for PracticeTime {
    fn from(now: Timestamp) -> Self {
        Self::utc(now)
    }
}

impl PracticeTime {
    /// Creates a local time from a timestamp and offset.
    pub const fn new(now: Timestamp, offset: UtcOffset) -> Self {
        Self { now, offset }
    }

    /// Creates a local time at UTC.
    pub const fn utc(now: Timestamp) -> Self {
        Self::new(now, UtcOffset::utc())
    }

    /// Local day number since the Unix epoch.
    pub fn day(self) -> i64 {
        day_of(self.now, self.offset)
    }
}

/// Local day number, cut at midnight of `offset`.
pub fn day_of(now: Timestamp, offset: UtcOffset) -> i64 {
    let local = now
        .0
        .saturating_add(i64::from(offset.minutes()).saturating_mul(MINUTES_MS));
    local.div_euclid(DAY_MS)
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

/// Number of new cards introduced on one local day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyNewCount {
    /// Local day number since the Unix epoch.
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
    /// Cards the scheduler holds in review or relearning state.
    pub learned: usize,
    /// New cards that may still be introduced today.
    pub new_available: usize,
    /// Earliest due time of a learned card due after `now`.
    pub next_due: Option<Timestamp>,
    /// Lines with wrong answers or lapses, hardest first.
    pub difficult_lines: Vec<DifficultLine>,
}

impl RepertoireProgress {
    /// Empty progress before any card was seen.
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_day(&mut self, time: PracticeTime) {
        let day = time.day();
        if self.daily.day != day {
            self.daily = DailyNewCount { day, count: 0 };
        }
    }

    /// Adds new cards due now and keeps progress of cards missing from the PGN.
    pub fn sync(&mut self, cards: &[Card], time: impl Into<PracticeTime>) {
        let time = time.into();
        self.ensure_day(time);
        let mut missing = Vec::new();
        for card in cards {
            if !self.cards.contains_key(&card.key) {
                missing.push(card);
            }
        }
        for card in missing {
            self.cards.insert(
                card.key.clone(),
                CardProgress {
                    review: new_card(time.now),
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
        time: impl Into<PracticeTime>,
    ) -> Result<ReviewItem, PracticeError> {
        let time = time.into();
        self.ensure_day(time);
        let entry = self.cards.get_mut(key).ok_or(PracticeError::UnknownCard)?;
        let was_new = entry.review.state == CardState::New;
        let item = Scheduler::app_defaults().schedule_grade(&entry.review, time.now, grade);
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

    /// Number of new cards introduced on `time`'s local day.
    pub fn new_cards_today(&self, time: impl Into<PracticeTime>) -> u32 {
        let time = time.into();
        if self.daily.day == time.day() {
            self.daily.count
        } else {
            0
        }
    }

    /// Computes repertoire statistics at `time`.
    pub fn stats(
        &self,
        repertoire: &Repertoire,
        time: impl Into<PracticeTime>,
        daily_limit: DailyLimit,
    ) -> PracticeStats {
        let time = time.into();
        let used = self.new_cards_today(time);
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
            if is_learned(review) {
                learned += 1;
            }
            if review.due <= time.now {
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
        let mut entries = Vec::new();
        let mut targets = BTreeSet::new();
        for card in repertoire.cards() {
            let Some(progress) = self.cards.get(&card.key) else {
                continue;
            };
            if progress.mistakes > 0 || progress.review.lapses > 0 {
                targets.insert(card.key.clone());
                entries.push((card.key.clone(), progress.clone()));
            }
        }
        if entries.is_empty() {
            return Vec::new();
        }
        let lines = repertoire.lines_to(&targets);
        let mut difficult: Vec<DifficultLine> = entries
            .into_iter()
            .map(|(key, progress)| DifficultLine {
                line: lines.get(&key).cloned().unwrap_or_default(),
                card: key,
                mistakes: progress.mistakes,
                lapses: progress.review.lapses,
                difficulty: progress.review.difficulty,
            })
            .collect();
        difficult.sort_by(|left, right| {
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
        difficult
    }
}

/// Whether a card has never been reviewed.
pub fn is_new(card: &ReviewCard) -> bool {
    card.state == CardState::New && card.reps == 0
}

/// Whether the scheduler considers a card learned.
pub fn is_learned(card: &ReviewCard) -> bool {
    matches!(card.state, CardState::Review | CardState::Relearning)
}

/// Whether a card is due at `now`.
pub fn is_due(card: &ReviewCard, now: Timestamp) -> bool {
    !is_new(card) && card.due <= now
}
