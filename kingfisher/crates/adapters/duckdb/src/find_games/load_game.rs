//! Loads one game as a mutable game tree.

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::find_games::{FindGamesError, LoadGameRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::GameTree;

use super::query_page::{check_cancel, database_error};
use super::search_database::open_search;
use crate::store_game::{STORED_ROW_COLUMNS, StoredRow, read_stored_row};

pub(crate) fn load_game(
    request: &LoadGameRequest,
    cancel: &Cancel,
) -> Result<GameTree, FindGamesError> {
    check_cancel(cancel)?;
    let search = open_search(&request.database)?;
    let Ok(id) = u32::try_from(request.id.0) else {
        return Err(FindGamesError::GameNotFound(request.id));
    };
    let sql = format!("SELECT {STORED_ROW_COLUMNS} FROM games WHERE id = ? LIMIT 1;");
    let mut statement = search.connection.prepare(&sql).map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter([Value::UInt(id)].iter()))
        .map_err(database_error)?;
    let Some(row) = rows.next().map_err(database_error)? else {
        return Err(FindGamesError::GameNotFound(request.id));
    };
    let stored = read_stored_row(row, 0).map_err(database_error)?;
    check_cancel(cancel)?;
    stored_to_tree(&stored)
}

fn stored_to_tree(row: &StoredRow) -> Result<GameTree, FindGamesError> {
    row.to_tree()
        .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))
}
