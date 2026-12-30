//! Values shown by the database page and its operation states.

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

/// Failure of a create, import or export action shown on the database page.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OperationError {
    /// The operation was cancelled.
    #[error("cancelled")]
    Cancelled,
    /// The target path is not a valid database file name.
    #[error("invalid database name")]
    InvalidTarget,
    /// The import or export source is not usable.
    #[error("invalid source")]
    InvalidSource,
    /// The adapter reported another failure.
    #[error("{0}")]
    Failed(String),
}

/// Form values of a new database.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatabaseCreateForm {
    /// Database file that must not exist yet.
    pub target: PathBuf,
    /// Display title.
    pub title: String,
    /// Description.
    pub description: String,
}

/// A database created successfully.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseCreated {
    /// New file path.
    pub path: PathBuf,
    /// Stored title.
    pub title: String,
    /// Stored description.
    pub description: String,
}

/// Request of an import shown by the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseImportRequest {
    /// Existing database.
    pub database: PathBuf,
    /// PGN sources, possibly compressed.
    pub sources: Vec<PathBuf>,
}

/// Phase of an import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DatabaseImportPhase {
    /// Reading and storing games.
    #[default]
    Reading,
    /// Building the position index.
    Sorting,
}

/// Counters of an import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabaseImportProgress {
    /// Source bytes read.
    pub bytes_read: u64,
    /// Games stored.
    pub games: u64,
    /// Damaged games seen.
    pub damaged_games: u64,
    /// Current phase.
    pub phase: DatabaseImportPhase,
}

/// Kind of damage in an imported game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseDamageKind {
    /// Invalid FEN.
    InvalidFen,
    /// Unsupported variant.
    UnsupportedVariant,
    /// Illegal move.
    IllegalMove,
    /// Unterminated comment.
    UnterminatedComment,
    /// Game too large.
    TooLarge,
}

/// One damaged imported game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseDamage {
    /// Source file.
    pub source: PathBuf,
    /// One-based game number in the source.
    pub game: u64,
    /// Byte offset in the source.
    pub byte_offset: u64,
    /// First problem found.
    pub kind: DatabaseDamageKind,
}

/// Result of an import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabaseImportSummary {
    /// Source bytes read.
    pub bytes_read: u64,
    /// Newly stored games.
    pub games: u64,
    /// Games already present.
    pub skipped_games: u64,
    /// Damaged games.
    pub damaged_games: u64,
}

/// Request of an export shown by the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseExportRequest {
    /// Database to export from.
    pub database: PathBuf,
    /// PGN destination.
    pub target: PathBuf,
}

/// Counters of an export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabaseExportProgress {
    /// Games written.
    pub games: u64,
    /// Bytes written.
    pub bytes: u64,
}

/// Result of an export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabaseExportSummary {
    /// Games written.
    pub games: u64,
    /// Bytes written.
    pub bytes: u64,
}
