//! Deleting games and freeing space in DuckDB files.

mod delete_games;
mod write_anew;

#[cfg(test)]
mod tests;

use std::path::Path;

use kingfisher_app::clean_database::{CleanDatabaseError, CleanDatabasePort, CleanReport};
use kingfisher_app::run_jobs::Cancel;

use crate::open_database::check_source::map_engine_error;
use crate::open_database::{Database, OpenError, OpenOutcome, open_database};

/// Cleans databases stored in DuckDB files.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbCleaner;

impl CleanDatabasePort for DuckDbCleaner {
    fn delete_games(&self, database: &Path, games: &[u64]) -> Result<u64, CleanDatabaseError> {
        delete_games::delete_games(database, games)
    }

    fn clean_up(
        &self,
        database: &Path,
        cancel: &Cancel,
    ) -> Result<CleanReport, CleanDatabaseError> {
        write_anew::clean_up(database, cancel)
    }
}

fn open_writable(path: &Path) -> Result<Database, CleanDatabaseError> {
    match open_database(path).map_err(|error| map_open_error(&error))? {
        OpenOutcome::Writable(database) => Ok(database),
        OpenOutcome::NewerFormat(_) => Err(CleanDatabaseError::NotUsable),
        OpenOutcome::ReadOnlyPlace(_) => Err(CleanDatabaseError::ReadOnly),
    }
}

fn map_open_error(error: &OpenError) -> CleanDatabaseError {
    match error {
        OpenError::NotFound(_) => CleanDatabaseError::NotFound,
        OpenError::NotAFile(_)
        | OpenError::NotADatabase(_)
        | OpenError::EmptyFile(_)
        | OpenError::OlderFormat(_)
        | OpenError::InvalidFormat(_) => CleanDatabaseError::NotUsable,
        OpenError::Locked(_) => CleanDatabaseError::InUse,
        OpenError::ReadOnlyFolder(_) | OpenError::ReadOnly(_) => CleanDatabaseError::ReadOnly,
        OpenError::DiskFull(_) => CleanDatabaseError::DiskFull,
        OpenError::Failed(_, detail) => CleanDatabaseError::Failed(detail.clone()),
    }
}

fn map_engine(path: &Path, error: &duckdb::Error) -> CleanDatabaseError {
    map_open_error(&map_engine_error(path, &error.to_string()))
}
