//! Writes parsed batches in single transactions with one appender writer.

use std::collections::HashSet;
use std::path::Path;

use duckdb::types::Value;
use duckdb::{Connection, params};
use kingfisher_app::import_games::{ImportGamesError, ImportProgress};
use kingfisher_app::run_jobs::Cancel;

use super::parse_batch::PreparedGame;
use super::read_games::BatchLimits;
use super::run_import::map_database_error;
use crate::open_database::store_schema;

/// Counters of one import run.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ImportStats {
    pub(crate) bytes_read: u64,
    pub(crate) games: u64,
    pub(crate) skipped_games: u64,
    pub(crate) damaged_games: u64,
}

impl ImportStats {
    pub(crate) fn progress(self) -> ImportProgress {
        ImportProgress {
            bytes_read: self.bytes_read,
            games: self.games,
            damaged_games: self.damaged_games,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WriterState {
    Ready,
    Abandoned,
}

/// Writes batches to one open writable connection.
pub(crate) struct BatchWriter<'a> {
    connection: &'a Connection,
    database: &'a Path,
    next_id: u32,
    position_runs: u64,
    position_rows: u64,
    initial_rows: u64,
    state: WriterState,
}

const MAX_POSITION_RUNS: u64 = 16;

type PositionRow = (u32, u32, u8);

impl<'a> BatchWriter<'a> {
    pub(crate) fn new(
        connection: &'a Connection,
        database: &'a Path,
    ) -> Result<Self, ImportGamesError> {
        let max_id: i64 = connection
            .query_row(
                "SELECT COALESCE(MAX(CAST(id AS BIGINT)), 0) FROM games;",
                [],
                |row| row.get(0),
            )
            .map_err(|error| map_database_error(database, &error))?;
        let next_id = next_game_id(max_id)?;
        let (position_runs, position_rows) = load_position_stats(connection, database)?;
        Ok(Self {
            connection,
            database,
            next_id,
            position_runs,
            position_rows,
            initial_rows: position_rows,
            state: WriterState::Ready,
        })
    }

    pub(crate) fn write_batch(
        &mut self,
        games: &[PreparedGame],
        cancel: &Cancel,
        stats: &mut ImportStats,
    ) -> Result<(), ImportGamesError> {
        self.ensure_ready()?;
        if games.is_empty() {
            return Ok(());
        }
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let accepted = self.select_new(games, stats)?;
        if accepted.is_empty() {
            return Ok(());
        }
        self.connection
            .execute_batch("BEGIN TRANSACTION;")
            .map_err(|error| map_database_error(self.database, &error))?;
        let result = self.append_transaction(&accepted, cancel);
        match result {
            Ok((next_id, added)) => {
                let runs = self.position_runs.saturating_add(1);
                let rows = self.position_rows.saturating_add(added);
                self.update_stats(runs, rows)?;
                self.commit()?;
                self.next_id = next_id;
                self.position_runs = runs;
                self.position_rows = rows;
                stats.games = stats.games.saturating_add(accepted.len() as u64);
                Ok(())
            }
            Err(error) => match self.rollback() {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(rollback_error),
            },
        }
    }

    fn append_transaction(
        &self,
        accepted: &[&PreparedGame],
        cancel: &Cancel,
    ) -> Result<(u32, u64), ImportGamesError> {
        let (next_id, mut positions) = self.append_games(accepted, cancel)?;
        positions.sort_unstable_by_key(|row| row.0);
        append_position_rows(self.connection, self.database, &positions, cancel)?;
        Ok((next_id, positions.len() as u64))
    }

    fn update_stats(&self, runs: u64, rows: u64) -> Result<(), ImportGamesError> {
        store_schema::write_info(
            self.connection,
            store_schema::POSITION_RUNS_KEY,
            &runs.to_string(),
        )
        .and_then(|()| {
            store_schema::write_info(
                self.connection,
                store_schema::POSITION_ROWS_KEY,
                &rows.to_string(),
            )
        })
        .map_err(|error| map_database_error(self.database, &error))
    }

    fn select_new<'b>(
        &self,
        games: &'b [PreparedGame],
        stats: &mut ImportStats,
    ) -> Result<Vec<&'b PreparedGame>, ImportGamesError> {
        let existing = self.existing_fingerprints(games)?;
        let mut batch_seen = HashSet::new();
        let mut accepted = Vec::new();
        for game in games {
            let Some(stored) = &game.stored else {
                continue;
            };
            let fingerprint = stored.fingerprint;
            if existing.contains(&fingerprint) || !batch_seen.insert(fingerprint) {
                stats.skipped_games = stats.skipped_games.saturating_add(1);
            } else {
                accepted.push(game);
            }
        }
        Ok(accepted)
    }

    fn existing_fingerprints(
        &self,
        games: &[PreparedGame],
    ) -> Result<HashSet<u64>, ImportGamesError> {
        let mut unique = HashSet::new();
        for game in games {
            if let Some(stored) = &game.stored {
                unique.insert(stored.fingerprint);
            }
        }
        if unique.is_empty() {
            return Ok(HashSet::new());
        }
        let values: Vec<Value> = unique.iter().copied().map(Value::UBigInt).collect();
        let mut statement = self
            .connection
            .prepare("SELECT fingerprint FROM games WHERE fingerprint = ANY(?);")
            .map_err(|error| map_database_error(self.database, &error))?;
        let rows = statement
            .query_map(params![Value::List(values)], |row| row.get::<_, u64>(0))
            .map_err(|error| map_database_error(self.database, &error))?;
        let mut existing = HashSet::new();
        for row in rows {
            let fingerprint = row.map_err(|error| map_database_error(self.database, &error))?;
            existing.insert(fingerprint);
        }
        Ok(existing)
    }

    fn append_games(
        &self,
        accepted: &[&PreparedGame],
        cancel: &Cancel,
    ) -> Result<(u32, Vec<PositionRow>), ImportGamesError> {
        let mut next_id = self.next_id;
        let mut assignments = Vec::with_capacity(accepted.len());
        {
            let mut appender = store_schema::game_appender(self.connection)
                .map_err(|error| map_database_error(self.database, &error))?;
            for &game in accepted {
                check_cancel(cancel)?;
                let id = next_id;
                next_id = next_id
                    .checked_add(1)
                    .ok_or(ImportGamesError::DatabaseFailed)?;
                append_game(&mut appender, game, id)
                    .map_err(|error| map_database_error(self.database, &error))?;
                assignments.push((id, game));
            }
            appender
                .flush()
                .map_err(|error| map_database_error(self.database, &error))?;
        }
        let mut positions = Vec::new();
        for (id, game) in assignments {
            let Some(stored) = &game.stored else {
                continue;
            };
            for position in &stored.positions {
                positions.push((position.hash, id, position.next_move));
            }
        }
        Ok((next_id, positions))
    }

    pub(crate) fn finish(&mut self, cancel: &Cancel) -> Result<(), ImportGamesError> {
        self.ensure_ready()?;
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let added = self.position_rows.saturating_sub(self.initial_rows);
        if needs_rewrite(self.position_runs, self.position_rows, added) {
            sort_positions(self.connection, self.database, cancel)?;
            self.position_runs = 1;
        }
        Ok(())
    }

    fn commit(&self) -> Result<(), ImportGamesError> {
        self.connection
            .execute_batch("COMMIT;")
            .map_err(|error| map_database_error(self.database, &error))
    }

    fn ensure_ready(&self) -> Result<(), ImportGamesError> {
        if self.state == WriterState::Abandoned {
            Err(ImportGamesError::DatabaseFailed)
        } else {
            Ok(())
        }
    }

    fn rollback(&mut self) -> Result<(), ImportGamesError> {
        match self.connection.execute_batch("ROLLBACK;") {
            Ok(()) => Ok(()),
            Err(error) => {
                self.state = WriterState::Abandoned;
                Err(map_database_error(self.database, &error))
            }
        }
    }
}

fn load_position_stats(
    connection: &Connection,
    database: &Path,
) -> Result<(u64, u64), ImportGamesError> {
    let runs = store_schema::read_info(connection, store_schema::POSITION_RUNS_KEY)
        .map_err(|error| map_database_error(database, &error))?;
    let rows = store_schema::read_info(connection, store_schema::POSITION_ROWS_KEY)
        .map_err(|error| map_database_error(database, &error))?;
    if let (Some(runs), Some(rows)) = (runs, rows)
        && let (Ok(runs), Ok(rows)) = (runs.parse::<u64>(), rows.parse::<u64>())
    {
        return Ok((runs, rows));
    }
    let existing: i64 = connection
        .query_row("SELECT COUNT(*) FROM positions;", [], |row| row.get(0))
        .map_err(|error| map_database_error(database, &error))?;
    let rows = u64::try_from(existing).map_err(|_| ImportGamesError::DatabaseFailed)?;
    Ok((u64::from(rows > 0), rows))
}

fn needs_rewrite(runs: u64, total_rows: u64, added_rows: u64) -> bool {
    runs > 1
        && (runs > MAX_POSITION_RUNS
            || u128::from(added_rows).saturating_mul(4) > u128::from(total_rows))
}

fn append_position_rows(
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

fn check_cancel(cancel: &Cancel) -> Result<(), ImportGamesError> {
    if cancel.is_cancelled() {
        Err(ImportGamesError::Cancelled)
    } else {
        Ok(())
    }
}

fn append_game(
    appender: &mut duckdb::Appender<'_>,
    game: &PreparedGame,
    id: u32,
) -> duckdb::Result<()> {
    let Some(stored) = &game.stored else {
        return Ok(());
    };
    let tags = stored.tags_blob();
    appender.append_row(params![
        id,
        stored.fingerprint,
        stored.white,
        stored.white_rating,
        stored.white_title,
        stored.black,
        stored.black_rating,
        stored.black_title,
        stored.event,
        stored.site,
        stored.round,
        stored.date,
        stored.date_key,
        stored.result(),
        stored.time_control,
        stored.ply_count,
        stored.start_fen,
        stored.moves,
        tags,
        stored.movetext,
    ])
}

fn next_game_id(max_id: i64) -> Result<u32, ImportGamesError> {
    let max = u64::try_from(max_id).map_err(|_| ImportGamesError::DatabaseFailed)?;
    max.checked_add(1)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or(ImportGamesError::DatabaseFailed)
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
    connection
        .execute_batch(
            "BEGIN TRANSACTION;
             DROP TABLE IF EXISTS positions_sorted;
             CREATE TABLE positions_sorted AS
                 SELECT hash, game_id, next_move FROM positions ORDER BY hash;
             DROP TABLE positions;
             ALTER TABLE positions_sorted RENAME TO positions;
             DELETE FROM db_info WHERE name = 'position_runs';
             INSERT INTO db_info (name, value) VALUES ('position_runs', '1');
             COMMIT;",
        )
        .map_err(|error| rollback_after_error(connection, database, &error))?;
    if cancel.is_cancelled() {
        return Err(ImportGamesError::Cancelled);
    }
    Ok(())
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

/// Flushes the write-ahead log into the database file.
pub(crate) fn checkpoint(connection: &Connection, database: &Path) -> Result<(), ImportGamesError> {
    connection
        .execute_batch("CHECKPOINT;")
        .map_err(|error| map_database_error(database, &error))
}

/// The default batch limits.
pub(crate) fn batch_limits() -> BatchLimits {
    BatchLimits {
        max_games: 4096,
        max_bytes: 8 * 1024 * 1024,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_rollback_abandons_the_writer_before_any_more_use() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("rollback.duckdb");
        let connection = Connection::open(&db).unwrap();
        store_schema::create_schema(&connection, "Rollback", "").unwrap();
        let mut writer = BatchWriter::new(&connection, &db).unwrap();
        assert!(writer.rollback().is_err());
        let cancel = Cancel::new();
        let mut stats = ImportStats::default();
        assert_eq!(
            writer.write_batch(&[], &cancel, &mut stats),
            Err(ImportGamesError::DatabaseFailed)
        );
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
