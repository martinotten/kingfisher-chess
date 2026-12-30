//! Builds the derived position index from the games table.

use std::path::Path;
use std::sync::Arc;

use duckdb::arrow::array::{UInt8Array, UInt32Array};
use duckdb::arrow::datatypes::{DataType, Field, Schema};
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::{Connection, params};
use kingfisher_app::import_games::ImportGamesError;
use kingfisher_app::run_jobs::Cancel;

use super::run_import::{map_database_error, map_open_error};
use crate::open_database::{OpenOutcome, open_database, store_schema};
use crate::store_game::{StoredPosition, replay_index_game};

const GAMES_PER_RUN: i64 = 50_000;
const ARROW_BATCH_ROWS: usize = 16_384;

type PositionRow = (u32, u8, u32);

struct IndexGame {
    id: u32,
    moves: Vec<u8>,
    start_fen: Option<String>,
    tag_names: Vec<u8>,
    tag_values: Vec<u8>,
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
    for game in games {
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let positions = replay_game(game)?;
        rows.extend(
            positions
                .into_iter()
                .map(|position| (position.hash, position.next_move, game.id)),
        );
    }
    Ok(rows)
}

fn replay_game(game: &IndexGame) -> Result<Vec<StoredPosition>, ImportGamesError> {
    replay_index_game(
        &game.moves,
        game.start_fen.as_deref(),
        &game.tag_names,
        &game.tag_values,
    )
    .map_err(|error| ImportGamesError::DatabaseFailed(error.to_string()))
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
    let schema = Arc::new(Schema::new(vec![
        Field::new("hash", DataType::UInt32, false),
        Field::new("next_move", DataType::UInt8, false),
        Field::new("game_id", DataType::UInt32, false),
    ]));
    let mut appender = store_schema::position_appender(connection)
        .map_err(|error| map_database_error(database, &error))?;
    for chunk in rows.chunks(ARROW_BATCH_ROWS) {
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let hashes = UInt32Array::from(chunk.iter().map(|row| row.0).collect::<Vec<_>>());
        let moves = UInt8Array::from(chunk.iter().map(|row| row.1).collect::<Vec<_>>());
        let games = UInt32Array::from(chunk.iter().map(|row| row.2).collect::<Vec<_>>());
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(hashes), Arc::new(moves), Arc::new(games)],
        )
        .map_err(|error| ImportGamesError::DatabaseFailed(error.to_string()))?;
        appender
            .append_record_batch(batch)
            .map_err(|error| map_database_error(database, &error))?;
    }
    appender
        .flush()
        .map_err(|error| map_database_error(database, &error))
}

fn abort(connection: &Connection, database: &Path, error: ImportGamesError) -> ImportGamesError {
    match connection.execute_batch("ROLLBACK;") {
        Ok(()) => error,
        Err(rollback_error) => map_database_error(database, &rollback_error),
    }
}
