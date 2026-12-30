//! Tables, columns and conversion helpers of the puzzle database format.

use std::path::Path;

use kingfisher_app::import_puzzles::ImportPuzzlesError;

use crate::open_database::OpenError;
use crate::open_database::check_source::{map_engine_error, map_io};

/// Version of the puzzle database layout written by this build.
pub(crate) const PUZZLE_FORMAT_VERSION: u32 = 1;
/// Number of 64-bit words in a puzzle's theme mask.
pub(crate) const THEME_WORDS: usize = 4;
/// Most themes one imported file may contain.
pub(crate) const MAX_THEMES: usize = THEME_WORDS * 64;

pub(crate) const PUZZLE_COLUMNS: &[&str] = &[
    "id",
    "puzzle_key",
    "fen",
    "moves",
    "rating",
    "rating_deviation",
    "popularity",
    "nb_plays",
    "theme0",
    "theme1",
    "theme2",
    "theme3",
];

const SCHEMA_SQL: &str = "
CREATE TABLE db_info (
    name VARCHAR PRIMARY KEY,
    value VARCHAR NOT NULL
);
CREATE TABLE puzzles (
    id UINTEGER NOT NULL,
    puzzle_key VARCHAR NOT NULL,
    fen VARCHAR NOT NULL,
    moves VARCHAR NOT NULL,
    rating USMALLINT NOT NULL,
    rating_deviation USMALLINT NOT NULL,
    popularity INTEGER NOT NULL,
    nb_plays UINTEGER NOT NULL,
    theme0 UBIGINT NOT NULL,
    theme1 UBIGINT NOT NULL,
    theme2 UBIGINT NOT NULL,
    theme3 UBIGINT NOT NULL
);
CREATE TABLE themes (
    id UINTEGER NOT NULL,
    name VARCHAR NOT NULL,
    puzzle_count UINTEGER NOT NULL
);
";

/// Creates the empty puzzle layout in a fresh database connection.
pub(crate) fn create_schema(
    connection: &duckdb::Connection,
    path: &Path,
) -> Result<(), ImportPuzzlesError> {
    connection.execute_batch(SCHEMA_SQL).or_database_error(path)
}

/// Writes one metadata value.
pub(crate) fn write_info(
    connection: &duckdb::Connection,
    path: &Path,
    name: &str,
    value: &str,
) -> Result<(), ImportPuzzlesError> {
    connection
        .execute(
            "INSERT INTO db_info (name, value) VALUES (?, ?);",
            duckdb::params![name, value],
        )
        .or_database_error(path)
        .map(|_| ())
}

/// Maps a DuckDB failure to a typed import error.
pub(crate) fn map_database(path: &Path, error: &duckdb::Error) -> ImportPuzzlesError {
    map_database_message(path, &error.to_string())
}

/// Classifies one DuckDB failure message with its file path.
pub(crate) fn map_database_message(path: &Path, message: &str) -> ImportPuzzlesError {
    match map_engine_error(path, message) {
        OpenError::DiskFull(_) => ImportPuzzlesError::DiskFull(path.to_path_buf()),
        OpenError::ReadOnlyFolder(_) => ImportPuzzlesError::ReadOnlyFolder(path.to_path_buf()),
        _ => ImportPuzzlesError::DatabaseFailed(message.to_owned()),
    }
}

/// Maps an input/output failure to a typed import error.
pub(crate) fn map_io_error(path: &Path, error: &std::io::Error) -> ImportPuzzlesError {
    match map_io(path, error) {
        OpenError::DiskFull(_) => ImportPuzzlesError::DiskFull(path.to_path_buf()),
        OpenError::ReadOnlyFolder(_) => ImportPuzzlesError::ReadOnlyFolder(path.to_path_buf()),
        OpenError::NotFound(_) => ImportPuzzlesError::MissingFolder(path.to_path_buf()),
        _ => ImportPuzzlesError::DatabaseFailed(error.to_string()),
    }
}

/// Maps an operating-system error while creating the temporary file.
pub(crate) fn map_open_error(target: &Path, error: &std::io::Error) -> ImportPuzzlesError {
    match error.kind() {
        std::io::ErrorKind::NotFound => ImportPuzzlesError::MissingFolder(target.to_path_buf()),
        _ => map_io_error(target, error),
    }
}

/// Maps DuckDB results with the puzzle database error classifier.
pub(crate) trait MapDatabase<T> {
    /// Returns the value or a typed database error.
    fn or_database_error(self, path: &Path) -> Result<T, ImportPuzzlesError>;
}

impl<T> MapDatabase<T> for duckdb::Result<T> {
    fn or_database_error(self, path: &Path) -> Result<T, ImportPuzzlesError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(map_database(path, &error)),
        }
    }
}

/// Maps filesystem results with the puzzle database error classifier.
pub(crate) trait MapIo<T> {
    /// Returns the value or a typed input/output error.
    fn or_io_error(self, path: &Path) -> Result<T, ImportPuzzlesError>;
}

impl<T> MapIo<T> for std::io::Result<T> {
    fn or_io_error(self, path: &Path) -> Result<T, ImportPuzzlesError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(map_io_error(path, &error)),
        }
    }
}
