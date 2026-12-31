//! Plain values of the import games flow.

use std::path::PathBuf;

/// What to import into which database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRequest {
    /// Existing database that receives the games.
    pub database: PathBuf,
    /// PGN files, optionally compressed as `.zst`, `.gz` or `.bz2`.
    pub sources: Vec<PathBuf>,
}

/// Which phase an import is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportPhase {
    /// Reading and storing games.
    #[default]
    Reading,
    /// Building and sorting the derived position index.
    Sorting,
}

/// Counters reported while an import runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportProgress {
    /// Source bytes read so far.
    pub bytes_read: u64,
    /// Bytes of all sources together.
    pub bytes_total: u64,
    /// Games stored so far.
    pub games: u64,
    /// Damaged games seen so far.
    pub damaged_games: u64,
    /// Current import phase.
    pub phase: ImportPhase,
}

/// How a game's text was damaged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageKind {
    /// A FEN tag could not be built into a position.
    InvalidFen,
    /// The Variant tag names an unsupported variant.
    UnsupportedVariant,
    /// A move or token could not be understood.
    IllegalMove,
    /// A comment had no closing brace.
    UnterminatedComment,
    /// The game exceeded the per-game size limit and was skipped.
    TooLarge,
}

/// One damaged game and where it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damage {
    /// Source file that contains the game.
    pub source: PathBuf,
    /// One-based number of the game in the source.
    pub game: u64,
    /// Byte offset of the game in the source text.
    pub byte_offset: u64,
    /// The first problem found in the game.
    pub kind: DamageKind,
}

/// Result of an import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// Source bytes read.
    pub bytes_read: u64,
    /// Games newly stored.
    pub games: u64,
    /// Games already present that were skipped.
    pub skipped_games: u64,
    /// Damaged games that were reported.
    pub damaged_games: u64,
}
