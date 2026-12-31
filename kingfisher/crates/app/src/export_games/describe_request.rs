//! Plain values of the export games flow.

use std::path::PathBuf;

/// Identity of one game inside a database.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameId(
    /// The numeric database id.
    pub u64,
);

/// Which games to export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportSelection {
    /// Every game in the database, in id order.
    All,
    /// The named games, in id order. Games that are gone meanwhile are left out.
    Games(Vec<GameId>),
}

/// What to export where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    /// Database that holds the games.
    pub database: PathBuf,
    /// File that receives the PGN text.
    pub target: PathBuf,
    /// Games to write.
    pub selection: ExportSelection,
}

/// Counters reported while an export runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportProgress {
    /// Games written so far.
    pub games: u64,
    /// PGN bytes written so far.
    pub bytes: u64,
}

/// Result of an export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportSummary {
    /// Games written.
    pub games: u64,
    /// PGN bytes written.
    pub bytes: u64,
}
