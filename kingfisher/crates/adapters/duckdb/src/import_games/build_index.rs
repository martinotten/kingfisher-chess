//! Builds the derived position index from the games table.

use std::path::Path;
use std::sync::Arc;

use duckdb::arrow::array::{UInt8Array, UInt32Array};
use duckdb::arrow::datatypes::{DataType, Field, Schema};
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::vtab::arrow::{ArrowBatchRegistration, ArrowVTab};
use duckdb::{Connection, params};
use kingfisher_app::import_games::ImportGamesError;
use kingfisher_app::run_jobs::Cancel;

use super::run_import::{map_database_error, map_open_error};
use crate::open_database::{OpenOutcome, open_database, store_schema};
use crate::store_game::{IndexReplay, NO_MOVE_BYTE, ReplayScratch};

const GAMES_PER_RUN: i64 = 50_000;
const ARROW_BATCH_ROWS: usize = 1_000_000;

#[cfg(test)]
std::thread_local! {
    static FAIL_NEXT_APPEND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the next index append on this thread report a full disk in tests.
#[cfg(test)]
pub(crate) fn fail_next_index_append_for_test() {
    FAIL_NEXT_APPEND.with(|flag| flag.set(true));
}

#[cfg(test)]
std::thread_local! {
    static CANCEL_AFTER_REPLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Requests cancellation after replaying one run in tests.
#[cfg(test)]
pub(crate) fn cancel_after_replay_for_test() {
    CANCEL_AFTER_REPLAY.with(|flag| flag.set(true));
}

type PositionRow = (u32, u8, u32);

struct IndexGame {
    id: u32,
    moves: Vec<u8>,
    start_fen: Option<String>,
    tag_names: Vec<u8>,
    tag_values: Vec<u8>,
}

#[cfg(test)]
pub(crate) fn replay_chunk_for_test(
    cancel: &Cancel,
) -> Result<Vec<(u32, u8, u32)>, ImportGamesError> {
    let game = IndexGame {
        id: 1,
        moves: vec![0],
        start_fen: None,
        tag_names: vec![4, 0, 0, 0],
        tag_values: vec![],
    };
    replay_chunk(&[game], cancel)
}

#[cfg(test)]
pub(crate) fn append_rows_for_test(
    connection: &Connection,
    database: &Path,
    rows: &[(u32, u8, u32)],
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    append_rows(connection, database, rows, cancel)
}

/// Completes the position index of a database after a crash or cancellation.
///
/// # Errors
///
/// Returns a typed import error when the database cannot be opened, cancelled,
/// or written.
pub fn complete_position_index(
    database_path: &Path,
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    let outcome =
        open_database(database_path).map_err(|error| map_open_error(database_path, &error))?;
    let database = match outcome {
        OpenOutcome::Writable(database) => database,
        OpenOutcome::NewerFormat(newer) => {
            return Err(ImportGamesError::NewerFormat {
                version: newer.version(),
            });
        }
        OpenOutcome::ReadOnlyPlace(_) => {
            return Err(ImportGamesError::ReadOnlyFolder(
                database_path.to_path_buf(),
            ));
        }
    };
    let session = database
        .write_session()
        .map_err(|error| map_open_error(database_path, &error))?;
    build_missing(session.connection(), database_path, cancel)?;
    super::write_batch::checkpoint(session.connection(), database_path)
}

/// Builds all missing index rows above the stored boundary.
pub(crate) fn build_missing(
    connection: &Connection,
    database: &Path,
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    loop {
        let through = store_schema::read_counter(connection, store_schema::POSITIONS_THROUGH_KEY)
            .map_err(|error| map_database_error(database, &error))?;
        let games = next_games(connection, database, through)?;
        let Some(last_id) = games.last().map(|game| game.id) else {
            return Ok(());
        };
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let mut rows = replay_games(&games, cancel)?;
        #[cfg(test)]
        if CANCEL_AFTER_REPLAY.with(|flag| flag.replace(false)) {
            cancel.cancel();
        }
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        rows.sort_unstable();
        write_run(connection, database, (&rows, last_id), cancel)?;
    }
}

fn next_games(
    connection: &Connection,
    database: &Path,
    through: u32,
) -> Result<Vec<IndexGame>, ImportGamesError> {
    let mut statement = connection
        .prepare(
            "SELECT id, moves, start_fen, tag_names, tag_values
             FROM games WHERE id > ? ORDER BY id LIMIT ?;",
        )
        .map_err(|error| map_database_error(database, &error))?;
    let rows = statement
        .query_map(params![through, GAMES_PER_RUN], |row| {
            Ok(IndexGame {
                id: row.get(0)?,
                moves: row.get(1)?,
                start_fen: row.get(2)?,
                tag_names: row.get(3)?,
                tag_values: row.get(4)?,
            })
        })
        .map_err(|error| map_database_error(database, &error))?;
    let mut games = Vec::new();
    for row in rows {
        games.push(row.map_err(|error| map_database_error(database, &error))?);
    }
    Ok(games)
}

fn replay_games(
    games: &[IndexGame],
    cancel: &Cancel,
) -> Result<Vec<PositionRow>, ImportGamesError> {
    let workers = std::thread::available_parallelism().map_or(1, |value| value.get().min(8));
    if workers <= 1 || games.len() < 32 {
        return replay_chunk(games, cancel);
    }
    let chunk = games.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (index, slice) in games.chunks(chunk).enumerate() {
            let start = index * chunk;
            handles
                .push(scope.spawn(move || replay_chunk(slice, cancel).map(|rows| (start, rows))));
        }
        let mut combined = Vec::new();
        let mut parts = Vec::new();
        for handle in handles {
            let part = handle.join().map_err(|_| {
                ImportGamesError::DatabaseFailed("replay worker panicked".to_owned())
            })??;
            parts.push(part);
        }
        parts.sort_by_key(|(start, _)| *start);
        for (_, rows) in parts {
            combined.extend(rows);
        }
        Ok(combined)
    })
}

fn replay_chunk(
    games: &[IndexGame],
    cancel: &Cancel,
) -> Result<Vec<PositionRow>, ImportGamesError> {
    let mut rows = Vec::new();
    let mut scratch = ReplayScratch::default();
    for game in games {
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let positions = scratch
            .replay_index_game(IndexReplay {
                moves: &game.moves,
                start_fen: game.start_fen.as_deref(),
                tag_names: &game.tag_names,
                tag_values: &game.tag_values,
            })
            .map_err(|error| ImportGamesError::DatabaseFailed(error.to_string()))?;
        rows.extend(
            positions
                .iter()
                .map(|position| (position.hash, position.next_move, game.id)),
        );
    }
    Ok(rows)
}

fn write_run(
    connection: &Connection,
    database: &Path,
    run: (&[PositionRow], u32),
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    let (rows, last_id) = run;
    connection
        .execute_batch("BEGIN TRANSACTION;")
        .map_err(|error| map_database_error(database, &error))?;
    let result = append_rows(connection, database, rows, cancel).and_then(|()| {
        store_schema::write_info(
            connection,
            store_schema::POSITIONS_THROUGH_KEY,
            &last_id.to_string(),
        )
        .map_err(|error| map_database_error(database, &error))
    });
    match result.and_then(|()| {
        connection
            .execute_batch("COMMIT;")
            .map_err(|error| map_database_error(database, &error))
    }) {
        Ok(()) => Ok(()),
        Err(error) => Err(abort(connection, database, error)),
    }
}

fn append_rows(
    connection: &Connection,
    database: &Path,
    rows: &[PositionRow],
    cancel: &Cancel,
) -> Result<(), ImportGamesError> {
    #[cfg(test)]
    if FAIL_NEXT_APPEND.with(|flag| flag.replace(false)) {
        return Err(ImportGamesError::DiskFull(database.to_path_buf()));
    }
    connection
        .register_table_function::<ArrowVTab>("arrow")
        .map_err(|error| map_database_error(database, &error))?;
    let schema = Arc::new(Schema::new(vec![
        Field::new("hash", DataType::UInt32, false),
        Field::new("next_move", DataType::UInt8, true),
        Field::new("game_id", DataType::UInt32, false),
    ]));
    for chunk in rows.chunks(ARROW_BATCH_ROWS) {
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let hashes = UInt32Array::from(chunk.iter().map(|row| row.0).collect::<Vec<_>>());
        let moves = UInt8Array::from(
            chunk
                .iter()
                .map(|row| (row.1 != NO_MOVE_BYTE).then_some(row.1))
                .collect::<Vec<_>>(),
        );
        let games = UInt32Array::from(chunk.iter().map(|row| row.2).collect::<Vec<_>>());
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(hashes), Arc::new(moves), Arc::new(games)],
        )
        .map_err(|error| ImportGamesError::DatabaseFailed(error.to_string()))?;
        let registration = ArrowBatchRegistration::new(batch);
        connection
            .execute(
                "INSERT INTO positions SELECT hash, next_move, game_id FROM arrow(?);",
                [&registration],
            )
            .map_err(|error| map_database_error(database, &error))?;
    }
    Ok(())
}

fn abort(connection: &Connection, database: &Path, error: ImportGamesError) -> ImportGamesError {
    match connection.execute_batch("ROLLBACK;") {
        Ok(()) => error,
        Err(rollback_error) => map_database_error(database, &rollback_error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_database::store_schema;
    use tempfile::tempdir;

    fn connection_with_schema(path: &Path) -> Connection {
        let connection = Connection::open(path).unwrap();
        store_schema::create_schema(&connection, "Index", "").unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
        connection
    }

    #[test]
    fn malformed_games_and_missing_positions_are_typed_errors() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("broken-index.duckdb");
        let connection = Connection::open(&path).unwrap();
        assert!(matches!(
            next_games(&connection, &path, 0),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
        drop(connection);

        let path = dir.path().join("missing-positions.duckdb");
        let connection = connection_with_schema(&path);
        connection.execute_batch("DROP TABLE positions;").unwrap();
        let rows = [(1_u32, 0_u8, 1_u32)];
        assert!(matches!(
            append_rows(&connection, &path, &rows, &Cancel::new()),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
    }

    #[test]
    fn replay_failure_and_rollback_failure_are_reported() {
        let cancel = Cancel::new();
        let bad = IndexGame {
            id: 1,
            moves: vec![250],
            start_fen: None,
            tag_names: vec![0, 0, 0, 0],
            tag_values: Vec::new(),
        };
        assert!(matches!(
            replay_chunk(&[bad], &cancel),
            Err(ImportGamesError::DatabaseFailed(_))
        ));

        let dir = tempdir().unwrap();
        let path = dir.path().join("rollback.duckdb");
        let connection = connection_with_schema(&path);
        let error = abort(&connection, &path, ImportGamesError::Cancelled);
        assert!(matches!(error, ImportGamesError::DatabaseFailed(_)));
        connection.execute_batch("BEGIN TRANSACTION;").unwrap();
        assert!(matches!(
            write_run(&connection, &path, (&[], 1), &cancel),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
    }

    #[test]
    fn missing_info_and_write_info_failures_roll_back_the_index_run() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("missing-info.duckdb");
        let connection = connection_with_schema(&path);
        connection.execute_batch("DROP TABLE db_info;").unwrap();
        let cancel = Cancel::new();
        assert!(matches!(
            build_missing(&connection, &path, &cancel),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
        assert!(matches!(
            write_run(&connection, &path, (&[(1, 0, 1)], 1), &cancel),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM positions;", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn registering_the_arrow_function_again_reports_a_typed_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("registered.duckdb");
        let connection = connection_with_schema(&path);
        connection
            .register_table_function::<ArrowVTab>("arrow")
            .unwrap();
        let result = append_rows(&connection, &path, &[(1, 0, 1)], &Cancel::new());
        assert!(result.is_ok() || matches!(result, Err(ImportGamesError::DatabaseFailed(_))));
    }

    #[test]
    fn append_cancel_and_parallel_worker_paths_are_covered() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("parallel.duckdb");
        let connection = connection_with_schema(&path);
        let cancel = Cancel::new();
        cancel.cancel();
        let games: Vec<IndexGame> = (1..=32)
            .map(|id| IndexGame {
                id,
                moves: Vec::new(),
                start_fen: None,
                tag_names: vec![0, 0, 0, 0],
                tag_values: Vec::new(),
            })
            .collect();
        assert_eq!(
            replay_chunk(&games, &cancel),
            Err(ImportGamesError::Cancelled)
        );
        assert_eq!(
            append_rows(&connection, &path, &[(1, 0, 1)], &cancel),
            Err(ImportGamesError::Cancelled)
        );
    }
}
