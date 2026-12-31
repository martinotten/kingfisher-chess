//! Writing single games into DuckDB files.

mod write_game;

#[cfg(test)]
mod tests;

use std::path::Path;

use kingfisher_app::insert_game::{InsertGameError, InsertGamePort, InsertGameRequest};
use kingfisher_domain::parse_pgn::parse_game;

use crate::open_database::check_source::map_engine_error;
use crate::open_database::{Database, OpenError, OpenOutcome, open_database};
use crate::store_game::encode_parsed_tree;

/// Writes single games into databases stored in DuckDB files.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbInserter;

impl InsertGamePort for DuckDbInserter {
    fn insert_game(&self, request: &InsertGameRequest) -> Result<u64, InsertGameError> {
        let path = &request.database;
        let game = encode_parsed_tree(&parse_game(&request.pgn).tree)
            .map_err(|error| InsertGameError::Failed(error.to_string()))?;
        let database = open_writable(path)?;
        let session = database
            .write_session()
            .map_err(|error| map_open_error(&error))?;
        let written = write_game::write_game(session.connection(), &game, request.replaces);
        written
            .map_err(|error| map_open_error(&map_engine_error(path, &error.to_string())))?
            .ok_or(InsertGameError::GameMissing)
    }
}

fn open_writable(path: &Path) -> Result<Database, InsertGameError> {
    match open_database(path).map_err(|error| map_open_error(&error))? {
        OpenOutcome::Writable(database) => Ok(database),
        OpenOutcome::NewerFormat(_) => Err(InsertGameError::NotUsable),
        OpenOutcome::ReadOnlyPlace(_) => Err(InsertGameError::ReadOnly),
    }
}

fn map_open_error(error: &OpenError) -> InsertGameError {
    match error {
        OpenError::NotFound(_) => InsertGameError::NotFound,
        OpenError::NotAFile(_)
        | OpenError::NotADatabase(_)
        | OpenError::EmptyFile(_)
        | OpenError::OlderFormat(_)
        | OpenError::InvalidFormat(_) => InsertGameError::NotUsable,
        OpenError::Locked(_) => InsertGameError::InUse,
        OpenError::ReadOnlyFolder(_) | OpenError::ReadOnly(_) => InsertGameError::ReadOnly,
        OpenError::DiskFull(_) => InsertGameError::DiskFull,
        OpenError::Failed(_, detail) => InsertGameError::Failed(detail.clone()),
    }
}
