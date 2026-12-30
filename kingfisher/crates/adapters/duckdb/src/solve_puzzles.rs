//! Read-only access to Kingfisher and legacy puzzle databases.

mod delete_file;
mod detect_schema;
mod next_legacy;
mod next_modern;
mod open_database;
mod query_info;
mod shuffle_cursor;

#[cfg(test)]
mod tests;

use std::path::Path;

use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleQuery, PuzzleDatabaseInfo, PuzzleDatabasePort, SolvePuzzlesError,
};

/// The DuckDB implementation of the puzzle database port.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbPuzzleDatabase;

impl DuckDbPuzzleDatabase {
    /// Creates a puzzle database reader.
    pub fn new() -> Self {
        Self
    }
}

impl PuzzleDatabasePort for DuckDbPuzzleDatabase {
    fn info(&self, database: &Path) -> Result<PuzzleDatabaseInfo, SolvePuzzlesError> {
        query_info::query_info(database)
    }

    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
    ) -> Result<Option<NextPuzzle>, SolvePuzzlesError> {
        let opened = open_database::open(query.database)?;
        match opened.schema {
            detect_schema::Schema::Modern => next_modern::next_puzzle(&opened, &query),
            detect_schema::Schema::Legacy => next_legacy::next_puzzle(&opened, &query),
        }
    }

    fn delete_database(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        delete_file::delete_database(database)
    }
}
