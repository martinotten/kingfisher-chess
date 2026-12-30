//! Values shown by the database management page.

use std::path::PathBuf;

/// One database file with the summary shown in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseEntry {
    /// Path of the `.duckdb` file.
    pub path: PathBuf,
    /// Display title stored in the file.
    pub title: String,
    /// Description stored in the file.
    pub description: String,
    /// File size in bytes.
    pub bytes: u64,
    /// Number of stored games.
    pub games: u64,
    /// Number of distinct player names.
    pub players: u64,
    /// Earliest known year, when dates exist.
    pub first_year: Option<u16>,
    /// Latest known year, when dates exist.
    pub last_year: Option<u16>,
}

/// A database operation that can be requested from the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatabaseOperation {
    /// Create a new database.
    Create,
    /// Import PGN sources into the selected database.
    Import,
    /// Export all games from the selected database.
    Export,
    /// Rename the selected database.
    Rename,
    /// Remove the selected database after confirmation.
    Remove,
}
