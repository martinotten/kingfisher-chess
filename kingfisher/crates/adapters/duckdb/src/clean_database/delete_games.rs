//! Deleting games together with their positions.

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::clean_database::CleanDatabaseError;

use crate::open_database::choose_games;

use super::{map_engine, map_open_error, open_writable};

/// A game nobody put anything into: no moves, no comments and the usual start.
const EMPTY_GAMES: &str = "ply_count = 0 AND movetext IS NULL AND start_fen IS NULL";

pub(super) fn delete_games(path: &Path, games: &[u64]) -> Result<u64, CleanDatabaseError> {
    if games.is_empty() {
        return Ok(0);
    }
    let database = open_writable(path)?;
    let session = database
        .write_session()
        .map_err(|error| map_open_error(&error))?;
    let connection = session.connection();
    choose_games(connection, games.iter().copied())
        .and_then(|chosen| delete_where(connection, chosen))
        .map_err(|error| map_engine(path, &error))
}

/// Deletes all games without content.
pub(super) fn delete_empty(connection: &Connection) -> duckdb::Result<u64> {
    delete_where(connection, EMPTY_GAMES)
}

/// A game and its positions go together or not at all.
fn delete_where(connection: &Connection, chosen: &str) -> duckdb::Result<u64> {
    let transaction = connection.unchecked_transaction()?;
    transaction.execute(
        &format!("DELETE FROM positions WHERE game_id IN (SELECT id FROM games WHERE {chosen});"),
        [],
    )?;
    let deleted = transaction.execute(&format!("DELETE FROM games WHERE {chosen};"), [])?;
    transaction.commit()?;
    connection.execute_batch("CHECKPOINT;")?;
    Ok(deleted as u64)
}
