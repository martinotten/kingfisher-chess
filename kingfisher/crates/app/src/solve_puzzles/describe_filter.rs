//! The rating and theme filter of a puzzle session.

use serde::{Deserialize, Serialize};

use super::describe_puzzle::Rating;

/// An inclusive range of puzzle ratings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RatingRange {
    /// Lowest accepted rating.
    pub min: Rating,
    /// Highest accepted rating.
    pub max: Rating,
}

impl RatingRange {
    /// Builds a range when `min <= max`.
    pub fn new(min: Rating, max: Rating) -> Option<Self> {
        (min <= max).then_some(Self { min, max })
    }

    /// Whether the range is ordered.
    pub fn is_valid(self) -> bool {
        self.min <= self.max
    }
}

impl Default for RatingRange {
    fn default() -> Self {
        Self {
            min: Rating::new(1000),
            max: Rating::new(1500),
        }
    }
}

/// Which puzzles a session offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PuzzleFilter {
    /// Accepted rating range.
    pub range: RatingRange,
    /// Themes every puzzle must carry; an empty list accepts every puzzle.
    pub themes: Vec<String>,
}

impl PuzzleFilter {
    /// Creates a filter with no theme restriction.
    pub fn new(range: RatingRange) -> Self {
        Self {
            range,
            themes: Vec::new(),
        }
    }

    /// Adds required themes.
    pub fn with_themes(mut self, themes: Vec<String>) -> Self {
        self.themes = themes;
        self
    }

    /// Whether the range and every theme name are usable.
    pub fn is_valid(&self) -> bool {
        self.range.is_valid() && themes_valid(&self.themes)
    }
}

/// Checks theme names without rejecting unusual characters.
pub(crate) fn themes_valid(themes: &[String]) -> bool {
    themes
        .iter()
        .all(|theme| !theme.is_empty() && !theme.chars().any(char::is_control))
}
