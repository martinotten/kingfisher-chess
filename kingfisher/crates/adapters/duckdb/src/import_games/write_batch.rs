//! Writes parsed batches in single transactions with one appender writer.

use std::collections::HashSet;
use std::path::Path;

use duckdb::types::Value;
use duckdb::{Connection, params};
use kingfisher_app::import_games::{ImportGamesError, ImportPhase, ImportProgress};
use kingfisher_app::run_jobs::Cancel;

use super::parse_batch::PreparedGame;
use super::read_games::BatchLimits;
use super::run_import::map_database_error;
use crate::open_database::store_schema;
use crate::store_game::StoredGame;

mod insert_positions;

pub(crate) use insert_positions::sort_positions;
use insert_positions::{append_position_rows, check_cancel};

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
            phase: ImportPhase::Reading,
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
        match self.append_transaction(&accepted, cancel) {
            Ok(outcome) => self.store_batch(accepted.len(), outcome, stats),
            Err(error) => Err(self.abort(error)),
        }
    }

    fn store_batch(
        &mut self,
        accepted: usize,
        outcome: (u32, u64),
        stats: &mut ImportStats,
    ) -> Result<(), ImportGamesError> {
        let (next_id, added) = outcome;
        let runs = self.position_runs.saturating_add(1);
        let rows = self.position_rows.saturating_add(added);
        let stored = self.update_stats(runs, rows).and_then(|()| self.commit());
        if let Err(error) = stored {
            return Err(self.abort(error));
        }
        self.next_id = next_id;
        self.position_runs = runs;
        self.position_rows = rows;
        stats.games = stats.games.saturating_add(accepted as u64);
        Ok(())
    }

    fn abort(&mut self, error: ImportGamesError) -> ImportGamesError {
        match self.rollback() {
            Ok(()) => error,
            Err(rollback_error) => rollback_error,
        }
    }

    fn append_transaction(
        &self,
        accepted: &[(&PreparedGame, &StoredGame)],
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
    ) -> Result<Vec<(&'b PreparedGame, &'b StoredGame)>, ImportGamesError> {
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
                accepted.push((game, stored));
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
        accepted: &[(&PreparedGame, &StoredGame)],
        cancel: &Cancel,
    ) -> Result<(u32, Vec<PositionRow>), ImportGamesError> {
        let mut next_id = self.next_id;
        let mut assignments = Vec::with_capacity(accepted.len());
        {
            let mut appender = store_schema::game_appender(self.connection)
                .map_err(|error| map_database_error(self.database, &error))?;
            for &(game, stored) in accepted {
                check_cancel(cancel)?;
                let id = next_id;
                next_id = increment_game_id(next_id)?;
                append_game(&mut appender, stored, id)
                    .map_err(|error| map_database_error(self.database, &error))?;
                assignments.push((id, game, stored));
            }
            appender
                .flush()
                .map_err(|error| map_database_error(self.database, &error))?;
        }
        let mut positions = Vec::new();
        for (id, _game, stored) in assignments {
            for position in &stored.positions {
                positions.push((position.hash, id, position.next_move));
            }
        }
        Ok((next_id, positions))
    }

    pub(crate) fn finish(
        &mut self,
        cancel: &Cancel,
        on_sort: &mut dyn FnMut(),
    ) -> Result<(), ImportGamesError> {
        self.ensure_ready()?;
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let added = self.position_rows.saturating_sub(self.initial_rows);
        if needs_rewrite(self.position_runs, self.position_rows, added) {
            on_sort();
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
            Err(ImportGamesError::DatabaseFailed(
                "the database writer was abandoned after a failed rollback".to_owned(),
            ))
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
    let rows = u64::try_from(existing.max(0)).unwrap_or_default();
    Ok((u64::from(rows > 0), rows))
}

fn needs_rewrite(runs: u64, total_rows: u64, added_rows: u64) -> bool {
    runs > 1
        && (runs > MAX_POSITION_RUNS
            || u128::from(added_rows).saturating_mul(4) > u128::from(total_rows))
}

/// Flushes the write-ahead log into the database file.
fn append_game(
    appender: &mut duckdb::Appender<'_>,
    stored: &StoredGame,
    id: u32,
) -> duckdb::Result<()> {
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
    let max = u64::try_from(max_id.max(0)).unwrap_or_default();
    let Some(value) = max.checked_add(1) else {
        return Err(ImportGamesError::DatabaseFailed(
            "game id overflow".to_owned(),
        ));
    };
    u32::try_from(value)
        .map_err(|_| ImportGamesError::DatabaseFailed("game id overflow".to_owned()))
}

fn increment_game_id(next_id: u32) -> Result<u32, ImportGamesError> {
    next_id
        .checked_add(1)
        .ok_or_else(|| ImportGamesError::DatabaseFailed("game id overflow".to_owned()))
}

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
    use kingfisher_domain::parse_pgn::parse_game;

    use super::*;
    use crate::store_game;

    fn setup(dir: &tempfile::TempDir) -> (std::path::PathBuf, Connection) {
        let db = dir.path().join("batch.duckdb");
        let connection = Connection::open(&db).unwrap();
        store_schema::create_schema(&connection, "Batch", "").unwrap();
        (db, connection)
    }

    fn prepared(pgn: &str) -> PreparedGame {
        let parsed = parse_game(pgn);
        PreparedGame {
            stored: Some(store_game::encode_parsed_tree(&parsed.tree).unwrap()),
            offset: 0,
            index: 1,
            damage: None,
        }
    }

    fn damage_only() -> PreparedGame {
        PreparedGame {
            stored: None,
            offset: 0,
            index: 1,
            damage: None,
        }
    }

    #[test]
    fn empty_cancelled_and_skipped_batches_leave_no_trace() {
        let dir = tempfile::tempdir().unwrap();
        let (db, connection) = setup(&dir);
        let mut writer = BatchWriter::new(&connection, &db).unwrap();
        let cancel = Cancel::new();
        let mut stats = ImportStats::default();
        assert_eq!(writer.write_batch(&[], &cancel, &mut stats), Ok(()));
        let stopped = Cancel::new();
        stopped.cancel();
        assert_eq!(
            writer.write_batch(&[damage_only()], &stopped, &mut stats),
            Err(ImportGamesError::Cancelled)
        );
        assert_eq!(
            writer.write_batch(&[damage_only()], &cancel, &mut stats),
            Ok(())
        );
        assert_eq!(stats.games, 0);
        assert_eq!(
            writer.finish(&stopped, &mut || {}),
            Err(ImportGamesError::Cancelled)
        );
        connection.execute_batch("BEGIN TRANSACTION;").unwrap();
        assert_eq!(writer.rollback(), Ok(()));
    }

    #[test]
    fn writer_setup_and_stat_fallback_report_database_errors() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("broken.duckdb");
        let connection = Connection::open(&db).unwrap();
        assert!(BatchWriter::new(&connection, &db).is_err());
        connection
            .execute_batch("CREATE TABLE games (id UINTEGER);")
            .unwrap();
        assert!(BatchWriter::new(&connection, &db).is_err());
    }

    #[test]
    fn missing_position_stats_fall_back_to_counting_rows() {
        let dir = tempfile::tempdir().unwrap();
        let (db, connection) = setup(&dir);
        connection
            .execute_batch(
                "DELETE FROM db_info WHERE name IN ('position_runs', 'position_rows');
                 INSERT INTO positions VALUES (1, 1, 2);",
            )
            .unwrap();
        assert_eq!(load_position_stats(&connection, &db), Ok((1, 1)));
        connection
            .execute_batch("UPDATE db_info SET value = 'bad' WHERE name = 'position_runs';")
            .unwrap();
        assert_eq!(load_position_stats(&connection, &db), Ok((1, 1)));
        connection.execute_batch("DELETE FROM positions;").unwrap();
        assert_eq!(load_position_stats(&connection, &db), Ok((0, 0)));
        connection.execute_batch("DROP TABLE positions;").unwrap();
        assert!(load_position_stats(&connection, &db).is_err());
    }

    #[test]
    fn a_duplicate_id_fails_append_and_rolls_back_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let (db, connection) = setup(&dir);
        let mut writer = BatchWriter::new(&connection, &db).unwrap();
        let cancel = Cancel::new();
        let mut stats = ImportStats::default();
        writer
            .write_batch(&[prepared("1. e4 *")], &cancel, &mut stats)
            .unwrap();
        writer.next_id = 1;
        let error = writer
            .write_batch(&[prepared("1. d4 *")], &cancel, &mut stats)
            .unwrap_err();
        assert!(matches!(error, ImportGamesError::DatabaseFailed(_)));
        assert!(error.to_string().contains("Duplicate"));
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM games;", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn broken_tables_report_errors_from_each_write_stage() {
        let dir = tempfile::tempdir().unwrap();
        let (db, connection) = setup(&dir);
        let mut writer = BatchWriter::new(&connection, &db).unwrap();
        connection
            .execute_batch(
                "DROP INDEX games_fingerprint_index;
                 ALTER TABLE games DROP COLUMN tags;",
            )
            .unwrap();
        let cancel = Cancel::new();
        let mut stats = ImportStats::default();
        assert!(
            writer
                .write_batch(&[prepared("1. e4 *")], &cancel, &mut stats)
                .is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        let (db, connection) = setup(&dir);
        let mut writer = BatchWriter::new(&connection, &db).unwrap();
        connection.execute_batch("DROP TABLE db_info;").unwrap();
        assert!(
            writer
                .write_batch(&[prepared("1. e4 *")], &cancel, &mut stats)
                .is_err()
        );
    }

    #[test]
    fn a_stats_failure_rolls_back_the_open_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let (db, connection) = setup(&dir);
        let mut writer = BatchWriter::new(&connection, &db).unwrap();
        connection.execute_batch("DROP TABLE db_info;").unwrap();
        let cancel = Cancel::new();
        let mut stats = ImportStats::default();
        assert!(
            writer
                .write_batch(&[prepared("1. e4 *")], &cancel, &mut stats)
                .is_err()
        );
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM games;", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM positions;", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        connection
            .execute_batch("BEGIN TRANSACTION; ROLLBACK;")
            .unwrap();
    }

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
        assert!(matches!(
            writer.write_batch(&[], &cancel, &mut stats),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
