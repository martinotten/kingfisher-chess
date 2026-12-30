//! Helpers for cancellation checks and appending sorted position rows.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use duckdb::Connection;

use kingfisher_app::import_games::ImportGamesError;
use kingfisher_app::run_jobs::Cancel;

use super::super::run_import::map_database_error;
use super::PositionRow;
use crate::open_database::store_schema;

pub(super) fn check_cancel(cancel: &Cancel) -> Result<(), ImportGamesError> {
    if cancel.is_cancelled() {
        Err(ImportGamesError::Cancelled)
    } else {
        Ok(())
    }
}

pub(super) fn append_position_rows(
    connection: &Connection,
    database: &Path,
    positions: &[PositionRow],
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    let mut appender = store_schema::position_appender(connection)
        .map_err(|error| map_database_error(database, &error))?;
    for &(hash, game_id, next_move) in positions {
        check_cancel(cancel)?;
        appender
            .append_row((hash, game_id, next_move))
            .map_err(|error| map_database_error(database, &error))?;
    }
    appender
        .flush()
        .map_err(|error| map_database_error(database, &error))
}

/// Rewrites the positions table in hash order after a completed import.
pub(crate) fn sort_positions(
    connection: &Connection,
    database: &Path,
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    if cancel.is_cancelled() {
        return Err(ImportGamesError::Cancelled);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let interrupt = connection.interrupt_handle();
    let cancel_token = cancel.clone();
    let stop_flag = Arc::clone(&stop);
    let watcher = std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            if cancel_token.is_cancelled() {
                interrupt.interrupt();
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    let result = connection.execute_batch(
        "BEGIN TRANSACTION;
         DROP TABLE IF EXISTS positions_sorted;
         CREATE TABLE positions_sorted AS
             SELECT hash, game_id, next_move FROM positions ORDER BY hash;
         DROP TABLE positions;
         ALTER TABLE positions_sorted RENAME TO positions;
         DELETE FROM db_info WHERE name = 'position_runs';
         INSERT INTO db_info (name, value) VALUES ('position_runs', '1');
         COMMIT;",
    );
    stop.store(true, Ordering::Relaxed);
    let _joined = watcher.join();
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            let mapped = rollback_after_error(connection, database, &error);
            if cancel.is_cancelled() {
                Err(ImportGamesError::Cancelled)
            } else {
                Err(mapped)
            }
        }
    }
}

fn rollback_after_error(
    connection: &Connection,
    database: &Path,
    original: &duckdb::Error,
) -> ImportGamesError {
    match connection.execute_batch("ROLLBACK;") {
        Ok(()) => map_database_error(database, original),
        Err(rollback_error) => map_database_error(database, &rollback_error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position() -> super::super::PositionRow {
        (1, 2, 3)
    }

    #[test]
    fn a_cancelled_append_check_reports_cancelled() {
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(check_cancel(&cancel), Err(ImportGamesError::Cancelled));
    }

    #[test]
    fn appending_positions_reports_missing_or_broken_tables() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("positions.duckdb");
        let connection = Connection::open(&database).unwrap();
        let positions = [position()];
        let cancel = Cancel::new();
        assert!(append_position_rows(&connection, &database, &positions, &cancel).is_err());
        connection
            .execute_batch(
                "CREATE TABLE positions (hash UINTEGER, game_id UINTEGER, next_move UTINYINT, required INTEGER NOT NULL);",
            )
            .unwrap();
        assert!(append_position_rows(&connection, &database, &positions, &cancel).is_err());
        connection
            .execute_batch(
                "DROP TABLE positions;
                 CREATE TABLE positions (hash UINTEGER, game_id UINTEGER, next_move UTINYINT CHECK (hash < 2));",
            )
            .unwrap();
        let too_big = [(5, 2, 3)];
        assert!(append_position_rows(&connection, &database, &too_big, &cancel).is_err());
    }

    #[test]
    fn sorting_positions_reports_errors_and_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("sort.duckdb");
        let connection = Connection::open(&database).unwrap();
        let cancel = Cancel::new();
        assert!(sort_positions(&connection, &database, &cancel).is_err());
        let failure = duckdb::Error::InvalidPath(std::path::PathBuf::from("query failed"));
        assert!(matches!(
            rollback_after_error(&connection, &database, &failure),
            ImportGamesError::DatabaseFailed(_)
        ));
    }
}
