//! Plain values of the import puzzles flow.

use std::path::PathBuf;

/// What to import where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRequest {
    /// Where the puzzles come from.
    pub source: PuzzleSource,
    /// File that receives the new puzzle database; it must not exist yet.
    pub target: PathBuf,
}

/// Where the puzzles of an import come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PuzzleSource {
    /// A Lichess puzzle CSV file, optionally compressed as `.zst`.
    File(PathBuf),
    /// The current list of Lichess, downloaded first.
    Lichess,
}

/// How much of a list arrived so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListDownload {
    /// Bytes received so far.
    pub received: u64,
    /// Size of the whole list, when the server says so.
    pub total: Option<u64>,
}

/// Counters reported while an import runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportProgress {
    /// Source bytes read so far.
    pub bytes_read: u64,
    /// Bytes of the whole source.
    pub source_bytes: u64,
    /// Puzzles stored so far.
    pub puzzles: u64,
    /// Invalid lines seen so far.
    pub invalid_lines: u64,
}

/// Why one CSV line was not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidLineReason {
    /// The line did not have the expected CSV shape.
    BadLine,
    /// The FEN could not be built into a chess position.
    BrokenFen,
    /// A number column was not a valid number.
    BadNumber,
    /// The move line had fewer than two moves.
    TooFewMoves,
    /// A listed move was not legal in its position.
    IllegalMove,
}

/// One invalid line and where it was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidLine {
    /// One-based line number in the CSV, counting the header.
    pub line: u64,
    /// The first problem found on the line.
    pub reason: InvalidLineReason,
}

/// Result of an import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// Source bytes read.
    pub bytes_read: u64,
    /// Puzzles stored.
    pub puzzles: u64,
    /// Invalid lines skipped.
    pub invalid_lines: u64,
}
