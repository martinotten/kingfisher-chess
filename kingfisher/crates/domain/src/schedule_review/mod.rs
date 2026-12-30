//! FSRS spaced-repetition scheduling for review cards.
//!
//! The algorithm matches `ts-fsrs` 3.5.1, including the deterministic
//! `seedrandom`-based interval fuzzing. Timestamps are Unix milliseconds.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

mod calculate_interval;
mod generate_random;
mod schedule_card;
mod undo_review;

pub use calculate_interval::{date_diff_days, date_scheduler, get_fuzz_range};

/// Default requested recall probability.
pub const DEFAULT_REQUEST_RETENTION: f64 = 0.9;
/// Default maximum review interval in days.
pub const DEFAULT_MAXIMUM_INTERVAL: i64 = 36_500;
/// Default for fuzzing intervals.
pub const DEFAULT_ENABLE_FUZZ: bool = false;
/// Default FSRS weights.
pub const DEFAULT_WEIGHTS: [f64; 17] = [
    0.5701, 1.4436, 4.1386, 10.9355, 5.1443, 1.2006, 0.8627, 0.0362, 1.629, 0.1342, 1.0166, 2.1174,
    0.0839, 0.3204, 1.4676, 0.219, 2.8237,
];

const DECAY: f64 = -0.5;

/// FSRS card state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CardState {
    /// Never reviewed.
    New = 0,
    /// In initial learning steps.
    Learning = 1,
    /// In long-term review.
    Review = 2,
    /// Relearning after a lapse.
    Relearning = 3,
}

impl CardState {
    /// Parses the numeric representation used by `ts-fsrs`.
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::New),
            1 => Some(Self::Learning),
            2 => Some(Self::Review),
            3 => Some(Self::Relearning),
            _ => None,
        }
    }
}

impl Serialize for CardState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

impl<'de> Deserialize<'de> for CardState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u8::deserialize(deserializer)?;
        Self::from_u8(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid state: {value}")))
    }
}

/// Rating stored in a review log; includes manual resets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ReviewRating {
    /// Manual reset or forget action.
    Manual = 0,
    /// Failed recall.
    Again = 1,
    /// Recalled with difficulty.
    Hard = 2,
    /// Recalled correctly.
    Good = 3,
    /// Recalled easily.
    Easy = 4,
}

impl ReviewRating {
    /// Parses the numeric representation used by `ts-fsrs`.
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Manual),
            1 => Some(Self::Again),
            2 => Some(Self::Hard),
            3 => Some(Self::Good),
            4 => Some(Self::Easy),
            _ => None,
        }
    }
}

impl Serialize for ReviewRating {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

impl<'de> Deserialize<'de> for ReviewRating {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u8::deserialize(deserializer)?;
        Self::from_u8(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid rating: {value}")))
    }
}

/// The four non-manual review grades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ReviewGrade {
    /// Failed recall.
    Again = 1,
    /// Recalled with difficulty.
    Hard = 2,
    /// Recalled correctly.
    Good = 3,
    /// Recalled easily.
    Easy = 4,
}

impl ReviewGrade {
    /// All grades in ascending order.
    pub const ALL: [ReviewGrade; 4] = [
        ReviewGrade::Again,
        ReviewGrade::Hard,
        ReviewGrade::Good,
        ReviewGrade::Easy,
    ];

    /// Parses the numeric representation used by `ts-fsrs`.
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Again),
            2 => Some(Self::Hard),
            3 => Some(Self::Good),
            4 => Some(Self::Easy),
            _ => None,
        }
    }

    /// Converts the grade to its logged rating.
    pub fn rating(self) -> ReviewRating {
        match self {
            Self::Again => ReviewRating::Again,
            Self::Hard => ReviewRating::Hard,
            Self::Good => ReviewRating::Good,
            Self::Easy => ReviewRating::Easy,
        }
    }

    fn number(self) -> f64 {
        self as u8 as f64
    }

    /// Parses names and numeric strings from fixtures.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "Again" | "again" | "1" => Some(Self::Again),
            "Hard" | "hard" | "2" => Some(Self::Hard),
            "Good" | "good" | "3" => Some(Self::Good),
            "Easy" | "easy" | "4" => Some(Self::Easy),
            _ => None,
        }
    }
}

impl Serialize for ReviewGrade {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

impl<'de> Deserialize<'de> for ReviewGrade {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u8::deserialize(deserializer)?;
        Self::from_u8(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid grade: {value}")))
    }
}

/// FSRS scheduler parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewParameters {
    /// Requested probability of recall at the due date.
    pub request_retention: f64,
    /// Upper bound for intervals in days.
    pub maximum_interval: i64,
    /// The 17 FSRS weights.
    pub w: [f64; 17],
    /// Whether intervals are fuzzed deterministically.
    pub enable_fuzz: bool,
}

impl Default for ReviewParameters {
    fn default() -> Self {
        Self {
            request_retention: DEFAULT_REQUEST_RETENTION,
            maximum_interval: DEFAULT_MAXIMUM_INTERVAL,
            w: DEFAULT_WEIGHTS,
            enable_fuzz: DEFAULT_ENABLE_FUZZ,
        }
    }
}

impl ReviewParameters {
    /// Parameters used by the practice view, with fuzzing enabled.
    pub fn app_defaults() -> Self {
        Self {
            enable_fuzz: true,
            ..Self::default()
        }
    }
}

/// A flashcard or repertoire position review card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewCard {
    /// Next due timestamp in Unix milliseconds.
    pub due: i64,
    /// Memory stability in days.
    pub stability: f64,
    /// Difficulty between 1 and 10.
    pub difficulty: f64,
    /// Days elapsed at the last review.
    pub elapsed_days: i64,
    /// Scheduled interval at the last review.
    pub scheduled_days: i64,
    /// Number of reviews.
    pub reps: u32,
    /// Number of lapses.
    pub lapses: u32,
    /// Current card state.
    pub state: CardState,
    /// Timestamp of the last review, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_review: Option<i64>,
}

/// Log entry describing one review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewLog {
    /// Grade or manual action.
    pub rating: ReviewRating,
    /// State before the review.
    pub state: CardState,
    /// Logical due timestamp recorded in the log.
    pub due: i64,
    /// Stability before the review.
    pub stability: f64,
    /// Difficulty before the review.
    pub difficulty: f64,
    /// Elapsed days used for the review.
    pub elapsed_days: i64,
    /// Elapsed days stored on the card before the review.
    pub last_elapsed_days: i64,
    /// Scheduled interval stored on the card before the review.
    pub scheduled_days: i64,
    /// Review timestamp in Unix milliseconds.
    pub review: i64,
}

/// One scheduled outcome with its review log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewItem {
    /// Card after the review.
    pub card: ReviewCard,
    /// Log of the review.
    pub log: ReviewLog,
}

/// The four possible outcomes of reviewing a card.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewChoices {
    /// Outcome for `Again`.
    pub again: ReviewItem,
    /// Outcome for `Hard`.
    pub hard: ReviewItem,
    /// Outcome for `Good`.
    pub good: ReviewItem,
    /// Outcome for `Easy`.
    pub easy: ReviewItem,
}

impl ReviewChoices {
    /// Returns the outcome for one grade.
    pub fn get(&self, grade: ReviewGrade) -> &ReviewItem {
        match grade {
            ReviewGrade::Again => &self.again,
            ReviewGrade::Hard => &self.hard,
            ReviewGrade::Good => &self.good,
            ReviewGrade::Easy => &self.easy,
        }
    }

    /// Returns all four outcomes in grade order.
    pub fn into_array(self) -> [ReviewItem; 4] {
        [self.again, self.hard, self.good, self.easy]
    }
}

/// Result of forgetting a card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgetOutcome {
    /// Reset card.
    pub card: ReviewCard,
    /// Log of the manual reset.
    pub log: ReviewLog,
}

/// Why a review could not be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewError {
    /// A manual reset or forget cannot be rolled back as a review.
    ManualRollback,
}

impl fmt::Display for ReviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ManualRollback => formatter.write_str("cannot roll back a manual rating"),
        }
    }
}

impl std::error::Error for ReviewError {}

/// Immutable FSRS scheduler configured with review parameters.
#[derive(Debug, Clone)]
pub struct Scheduler {
    params: ReviewParameters,
    interval_modifier: f64,
    factor: f64,
}

/// Creates an empty card due at `now_ms`.
pub fn new_card(now_ms: i64) -> ReviewCard {
    ReviewCard {
        due: now_ms,
        stability: 0.0,
        difficulty: 0.0,
        elapsed_days: 0,
        scheduled_days: 0,
        reps: 0,
        lapses: 0,
        state: CardState::New,
        last_review: None,
    }
}
