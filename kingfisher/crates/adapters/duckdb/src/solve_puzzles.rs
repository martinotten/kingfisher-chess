//! Read-only access to Kingfisher and legacy puzzle databases.

mod delete_file;
mod detect_schema;
mod find_matches;
mod find_row;
mod open_database;
mod query_handle;
mod query_info;
mod shuffle_cursor;

#[cfg(test)]
mod tests;

use std::path::Path;

use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{OpenedPuzzleDatabase, PuzzleDatabasePort, SolvePuzzlesError};

/// The DuckDB implementation of the puzzle database port.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbPuzzleDatabase;

impl DuckDbPuzzleDatabase {
    /// Creates a puzzle database opener.
    pub fn new() -> Self {
        Self
    }
}

impl PuzzleDatabasePort for DuckDbPuzzleDatabase {
    fn open(
        &self,
        database: &Path,
        cancel: &Cancel,
    ) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError> {
        open_database::open_database(database, cancel)
    }

    fn delete_database(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        delete_file::delete_database(database)
    }
}
