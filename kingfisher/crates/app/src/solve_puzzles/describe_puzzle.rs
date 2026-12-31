//! Values that identify and describe one puzzle and a puzzle database.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Identity of one puzzle inside its database.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PuzzleId(String);

impl PuzzleId {
    /// Creates an id from its stored text.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The stored text of the id.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PuzzleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A puzzle difficulty rating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Rating(u16);

impl Rating {
    /// Creates a rating value.
    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    /// The plain rating number.
    pub const fn value(self) -> u16 {
        self.0
    }
}

/// One puzzle with its starting position, solution line and metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Puzzle {
    /// Identity inside the database.
    pub id: PuzzleId,
    /// FEN before the opponent's first move.
    pub fen: String,
    /// Space-separated UCI solution line; the first move is the opponent's.
    pub moves: String,
    /// Puzzle difficulty rating.
    pub rating: Rating,
    /// Rating uncertainty as stored in the source.
    pub rating_deviation: u16,
    /// Popularity score as stored in the source.
    pub popularity: i32,
    /// Number of plays as stored in the source.
    pub nb_plays: u32,
    /// Theme names attached to the puzzle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<String>,
}

/// One theme and how many puzzles carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeCount {
    /// Theme name.
    pub name: String,
    /// Number of puzzles with this theme.
    pub count: u64,
}

/// Summary of a puzzle database for its list row and filter panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleDatabaseInfo {
    /// Number of stored puzzles.
    pub puzzle_count: u64,
    /// Lowest and highest puzzle rating, or `None` for an empty database.
    pub rating_range: Option<RatingRange>,
    /// Theme names with counts, ordered by name.
    pub themes: Vec<ThemeCount>,
}

use super::describe_filter::RatingRange;
