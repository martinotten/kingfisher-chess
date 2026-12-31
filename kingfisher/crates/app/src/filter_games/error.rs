//! Why a game filter or board condition was refused.

/// Invalid filter or board condition value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FilterError {
    /// A rating range has its lower bound above the upper bound.
    #[error("the rating range is reversed")]
    InvalidRatingRange,
    /// The minimum length is above the maximum length.
    #[error("the length range is reversed")]
    InvalidLengthRange,
    /// A player filter neither names a player nor sets a rating range.
    #[error("a player filter needs a name or a rating range")]
    EmptyPlayerFilter,
    /// A search name is empty.
    #[error("a player name search is empty")]
    EmptyPlayerName,
    /// A date could not be read.
    #[error("the date is invalid: {0}")]
    InvalidDate(String),
    /// The date range starts after it ends.
    #[error("the date range is reversed")]
    InvalidDateRange,
    /// A square is both required occupied and required empty, or repeated.
    #[error("the square conditions conflict")]
    ConflictingSquares,
    /// A step list has no steps.
    #[error("the condition has no steps")]
    EmptySteps,
    /// A step has no rules.
    #[error("a condition step has no rules")]
    EmptyStep,
    /// A step contains the same rule kind twice.
    #[error("a condition step repeats a rule kind")]
    DuplicateRule,
    /// A position in a condition is not a legal chess position.
    #[error("a condition contains an invalid position: {0}")]
    InvalidPosition(String),
}
