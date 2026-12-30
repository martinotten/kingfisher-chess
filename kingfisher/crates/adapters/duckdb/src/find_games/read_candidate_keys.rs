//! Reads ordered `(id, key)` pages for cursor-based scans.

use duckdb::types::Value;
use kingfisher_app::find_games::{FindGamesError, GameCursor, GameId};
use kingfisher_app::run_jobs::Cancel;

use super::query_page::{check_cancel, database_error};

pub(super) const KEY_BATCH: usize = 4_096;

pub(super) fn initial_key_batch(limit: usize) -> usize {
    limit.clamp(4, KEY_BATCH)
}

pub(super) fn grow_key_batch(batch: usize) -> usize {
    batch.saturating_mul(2).min(KEY_BATCH)
}

pub(super) fn key_cursor(id: u32, sort_key: i64) -> GameCursor {
    GameCursor {
        sort_key,
        id: GameId(u64::from(id)),
    }
}

pub(super) fn read_keys(
    connection: &duckdb::Connection,
    sql: &str,
    params: &[Value],
    cancel: &Cancel,
) -> Result<Vec<(u32, i64)>, FindGamesError> {
    let mut statement = connection.prepare(sql).map_err(database_error)?;
    let mut rows = statement
        .query(duckdb::params_from_iter(params.iter()))
        .map_err(database_error)?;
    let mut keys = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(cancel)?;
        let id: u32 = row.get(0).map_err(database_error)?;
        let sort_key: i64 = row.get(1).map_err(database_error)?;
        keys.push((id, sort_key));
    }
    Ok(keys)
}
