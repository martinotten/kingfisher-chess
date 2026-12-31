//! Writes parsed batches of games in single transactions with one appender writer.

use std::collections::HashSet;
use std::path::Path;

use duckdb::{Connection, params};
use kingfisher_app::import_games::{ImportGamesError, ImportProgress};
use kingfisher_app::run_jobs::Cancel;

use super::parse_batch::PreparedGame;
use super::read_games::BatchLimits;
use super::run_import::map_database_error;
use crate::open_database::store_schema::{self, HIGHEST_GAME_ID_KEY, SEARCH_FOLD_KEY};
use kingfisher_app::filter_games::{FoldMode, fold_mode_for_text};

use crate::filter_games::{fold_mode_name, parse_fold_mode};
use crate::store_game::StoredGame;

/// Counters of one import run.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ImportStats {
    pub(crate) bytes_read: u64,
    pub(crate) bytes_total: u64,
    pub(crate) games: u64,
    pub(crate) skipped_games: u64,
    pub(crate) damaged_games: u64,
}

impl ImportStats {
    pub(crate) fn progress(self) -> ImportProgress {
        ImportProgress {
            bytes_read: self.bytes_read,
            bytes_total: self.bytes_total,
            games: self.games,
            damaged_games: self.damaged_games,
            phase: kingfisher_app::import_games::ImportPhase::Reading,
        }
    }
}

#[cfg(test)]
std::thread_local! {
    static FAIL_NEXT_WRITE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the next write batch on this thread fail in tests.
#[cfg(test)]
pub(crate) fn fail_next_write_for_test() {
    FAIL_NEXT_WRITE.with(|flag| flag.set(true));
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
    known_fingerprints: HashSet<u64>,
    state: WriterState,
    fold_mode: FoldMode,
    persisted_fold: Option<FoldMode>,
}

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
        let stored_highest =
            store_schema::read_counter(connection, store_schema::HIGHEST_GAME_ID_KEY)
                .map_err(|error| map_database_error(database, &error))?;
        let indexed_through =
            store_schema::read_counter(connection, store_schema::POSITIONS_THROUGH_KEY)
                .map_err(|error| map_database_error(database, &error))?;
        let highest = max_id
            .max(i64::from(stored_highest))
            .max(i64::from(indexed_through));
        let next_id = next_game_id(highest)?;
        let known_fingerprints = load_fingerprints(connection, database)?;
        let stored_fold = connection
            .query_row(
                "SELECT value FROM db_info WHERE name = ? LIMIT 1;",
                params![store_schema::SEARCH_FOLD_KEY],
                |row| row.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten();
        let persisted_fold = stored_fold.as_deref().and_then(parse_fold_mode);
        let fold_mode = persisted_fold.unwrap_or(if highest > 0 {
            FoldMode::Full
        } else {
            FoldMode::Ascii
        });
        Ok(Self {
            connection,
            database,
            next_id,
            known_fingerprints,
            state: WriterState::Ready,
            fold_mode,
            persisted_fold,
        })
    }

    pub(crate) fn write_batch(
        &mut self,
        games: &[PreparedGame],
        cancel: &Cancel,
        stats: &mut ImportStats,
    ) -> Result<(), ImportGamesError> {
        self.ensure_ready()?;
        #[cfg(test)]
        if FAIL_NEXT_WRITE.with(|flag| flag.replace(false)) {
            return Err(ImportGamesError::DatabaseFailed(
                "injected write failure".to_owned(),
            ));
        }
        if games.is_empty() {
            return Ok(());
        }
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let accepted = self.select_new(games, stats);
        if accepted.is_empty() {
            return Ok(());
        }
        let new_fold = self.next_fold(&accepted);
        let fold_changed = self.persisted_fold != Some(new_fold);
        self.connection
            .execute_batch("BEGIN TRANSACTION;")
            .map_err(|error| map_database_error(self.database, &error))?;
        let result = self.append_games(&accepted, cancel).and_then(|next_id| {
            self.write_batch_metadata(next_id, new_fold, fold_changed)?;
            self.commit().map(|()| next_id)
        });
        match result {
            Ok(next_id) => {
                self.next_id = next_id;
                self.fold_mode = new_fold;
                if fold_changed {
                    self.persisted_fold = Some(new_fold);
                }
                for &(_, stored) in &accepted {
                    self.known_fingerprints.insert(stored.fingerprint);
                }
                stats.games = stats.games.saturating_add(accepted.len() as u64);
                Ok(())
            }
            Err(error) => Err(self.abort(error)),
        }
    }

    fn next_fold(&self, accepted: &[(&PreparedGame, &StoredGame)]) -> FoldMode {
        let mut fold = self.fold_mode;
        for &(_, stored) in accepted {
            fold = fold.max(stored_game_fold_mode(stored));
            if fold == FoldMode::Full {
                break;
            }
        }
        fold
    }

    fn write_batch_metadata(
        &self,
        next_id: u32,
        new_fold: FoldMode,
        fold_changed: bool,
    ) -> Result<(), ImportGamesError> {
        let highest = next_id
            .checked_sub(1)
            .ok_or_else(|| ImportGamesError::DatabaseFailed("game id overflow".to_owned()))?;
        self.write_info(HIGHEST_GAME_ID_KEY, &highest.to_string())?;
        if fold_changed {
            self.write_info(SEARCH_FOLD_KEY, fold_mode_name(new_fold))?;
        }
        Ok(())
    }

    fn write_info(&self, key: &str, value: &str) -> Result<(), ImportGamesError> {
        store_schema::write_info(self.connection, key, value)
            .map_err(|error| map_database_error(self.database, &error))
    }

    fn abort(&mut self, error: ImportGamesError) -> ImportGamesError {
        match self.rollback() {
            Ok(()) => error,
            Err(rollback_error) => rollback_error,
        }
    }

    fn select_new<'b>(
        &self,
        games: &'b [PreparedGame],
        stats: &mut ImportStats,
    ) -> Vec<(&'b PreparedGame, &'b StoredGame)> {
        let mut batch_seen = HashSet::new();
        let mut accepted = Vec::new();
        for game in games {
            let Some(stored) = &game.stored else {
                continue;
            };
            let fingerprint = stored.fingerprint;
            if self.known_fingerprints.contains(&fingerprint) || !batch_seen.insert(fingerprint) {
                stats.skipped_games = stats.skipped_games.saturating_add(1);
            } else {
                accepted.push((game, stored));
            }
        }
        accepted
    }

    fn append_games(
        &self,
        accepted: &[(&PreparedGame, &StoredGame)],
        cancel: &Cancel,
    ) -> Result<u32, ImportGamesError> {
        let mut next_id = self.next_id;
        let mut appender = store_schema::game_appender(self.connection)
            .map_err(|error| map_database_error(self.database, &error))?;
        for &(_, stored) in accepted {
            check_cancel(cancel)?;
            append_game(&mut appender, stored, next_id)
                .map_err(|error| map_database_error(self.database, &error))?;
            next_id = increment_game_id(next_id)?;
        }
        appender
            .flush()
            .map_err(|error| map_database_error(self.database, &error))?;
        Ok(next_id)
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

fn stored_game_fold_mode(stored: &StoredGame) -> FoldMode {
    let fields = [
        stored.white.as_deref(),
        stored.black.as_deref(),
        stored.event.as_deref(),
        stored.site.as_deref(),
        stored.round.as_deref(),
        stored.date.as_deref(),
        stored.time_control.as_deref(),
        stored.movetext.as_deref(),
    ];
    let mut mode = FoldMode::Ascii;
    for value in fields.into_iter().flatten() {
        mode = mode.max(fold_mode_for_text(value));
        if mode == FoldMode::Full {
            break;
        }
    }
    mode
}

fn load_fingerprints(
    connection: &Connection,
    database: &Path,
) -> Result<HashSet<u64>, ImportGamesError> {
    let mut statement = connection
        .prepare("SELECT fingerprint FROM games;")
        .map_err(|error| map_database_error(database, &error))?;
    let rows = statement
        .query_map([], |row| row.get::<_, u64>(0))
        .map_err(|error| map_database_error(database, &error))?;
    let mut fingerprints = HashSet::new();
    for row in rows {
        let fingerprint = row.map_err(|error| map_database_error(database, &error))?;
        fingerprints.insert(fingerprint);
    }
    Ok(fingerprints)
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
    stored: &StoredGame,
    id: u32,
) -> duckdb::Result<()> {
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
        stored.tag_names,
        stored.tag_values,
        stored.movetext,
    ])
}

fn next_game_id(max_id: i64) -> Result<u32, ImportGamesError> {
    let max = u64::try_from(max_id.max(0)).unwrap_or_default();
    u32::try_from(max.saturating_add(1))
        .map_err(|_| ImportGamesError::DatabaseFailed("game id overflow".to_owned()))
}

fn increment_game_id(next_id: u32) -> Result<u32, ImportGamesError> {
    next_id
        .checked_add(1)
        .ok_or_else(|| ImportGamesError::DatabaseFailed("game id overflow".to_owned()))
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
    use kingfisher_app::import_games::{DamageKind, ImportPhase};
    use tempfile::tempdir;

    use crate::open_database::store_schema;
    use crate::store_game::encode_plain_pgn;

    fn prepared(text: &str, index: u64) -> PreparedGame {
        PreparedGame {
            stored: Some(encode_plain_pgn(text).unwrap().unwrap()),
            offset: 0,
            index,
            damage: Some(DamageKind::IllegalMove),
        }
    }

    fn open_database(path: &Path) -> Connection {
        let connection = Connection::open(path).unwrap();
        store_schema::create_schema(&connection, "Writer", "").unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
        connection
    }

    #[test]
    fn empty_cancelled_and_duplicate_batches_are_skipped() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("writer.duckdb");
        let connection = open_database(&path);
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let mut stats = ImportStats::default();
        writer.write_batch(&[], &Cancel::new(), &mut stats).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let game = prepared("[White \"A\"]\n\n1. e4 *", 1);
        assert_eq!(
            writer.write_batch(&[game], &cancel, &mut stats),
            Err(ImportGamesError::Cancelled)
        );
        assert_eq!(check_cancel(&cancel), Err(ImportGamesError::Cancelled));
        assert_eq!(stats.progress().phase, ImportPhase::Reading);
        assert_eq!(stats.games, 0);
        let first = prepared("[White \"A\"]\n\n1. e4 *", 1);
        let duplicate = prepared("[White \"A\"]\n\n1. e4 *", 2);
        writer
            .write_batch(&[first, duplicate], &Cancel::new(), &mut stats)
            .unwrap();
        assert_eq!((stats.games, stats.skipped_games), (1, 1));
        let again = prepared("[White \"A\"]\n\n1. e4 *", 3);
        writer
            .write_batch(&[again], &Cancel::new(), &mut stats)
            .unwrap();
        assert_eq!((stats.games, stats.skipped_games), (1, 2));
        assert_eq!(writer.known_fingerprints.len(), 1);
        assert_eq!(writer.ensure_ready(), Ok(()));
    }

    #[test]
    fn rollback_failures_abandon_the_writer_and_abort_keeps_errors() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rollback.duckdb");
        let connection = open_database(&path);
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let game = prepared("[White \"A\"]\n\n1. e4 *", 1);
        let stored = game.stored.as_ref().unwrap();
        let accepted = [(&game, stored)];
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(
            writer.append_games(&accepted, &cancel),
            Err(ImportGamesError::Cancelled)
        );

        connection.execute_batch("BEGIN TRANSACTION;").unwrap();
        assert_eq!(
            writer.abort(ImportGamesError::Cancelled),
            ImportGamesError::Cancelled
        );
        let rollback_error = writer.abort(ImportGamesError::Cancelled);
        assert!(matches!(
            rollback_error,
            ImportGamesError::DatabaseFailed(_)
        ));
        assert_eq!(writer.state, WriterState::Abandoned);
        let mut stats = ImportStats::default();
        assert!(matches!(
            writer.write_batch(&[], &Cancel::new(), &mut stats),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
    }

    #[test]
    fn transaction_failures_and_malformed_tables_are_mapped() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("transaction.duckdb");
        let connection = open_database(&path);
        connection.execute_batch("BEGIN TRANSACTION;").unwrap();
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let mut stats = ImportStats::default();
        let game = prepared("[White \"A\"]\n\n1. e4 *", 1);
        assert!(matches!(
            writer.write_batch(&[game], &Cancel::new(), &mut stats),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
        connection.execute_batch("ROLLBACK;").unwrap();

        let missing_columns = dir.path().join("missing.duckdb");
        let malformed = Connection::open(&missing_columns).unwrap();
        malformed
            .execute_batch("CREATE TABLE games (id UINTEGER);")
            .unwrap();
        assert!(matches!(
            BatchWriter::new(&malformed, &missing_columns),
            Err(ImportGamesError::DatabaseFailed(_))
        ));

        let bad_columns = dir.path().join("bad-columns.duckdb");
        let partial = Connection::open(&bad_columns).unwrap();
        partial
            .execute_batch(
                "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
                 CREATE TABLE games (id UINTEGER, fingerprint UBIGINT);",
            )
            .unwrap();
        let mut writer = BatchWriter::new(&partial, &bad_columns).unwrap();
        let game = prepared("[White \"A\"]\n\n1. e4 *", 1);
        assert!(matches!(
            writer.write_batch(&[game], &Cancel::new(), &mut stats),
            Err(ImportGamesError::DatabaseFailed(_))
        ));

        let bad_type = dir.path().join("bad-type.duckdb");
        let typed = Connection::open(&bad_type).unwrap();
        typed
            .execute_batch("CREATE TABLE games (id UINTEGER, fingerprint VARCHAR); INSERT INTO games VALUES (1, 'abc');")
            .unwrap();
        assert!(matches!(
            BatchWriter::new(&typed, &bad_type),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
    }

    #[test]
    fn a_missing_required_column_fails_during_append_or_flush() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("required.duckdb");
        let connection = open_database(&path);
        connection
            .execute_batch(
                "ALTER TABLE games ADD COLUMN extra INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE games ALTER COLUMN extra DROP DEFAULT;",
            )
            .unwrap();
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let mut stats = ImportStats::default();
        let game = prepared("[White \"A\"]\n\n1. e4 *", 1);
        assert!(matches!(
            writer.write_batch(&[game], &Cancel::new(), &mut stats),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
    }

    #[test]
    fn missing_id_column_and_wrong_id_type_report_errors() {
        let dir = tempdir().unwrap();
        let no_id = dir.path().join("no-id.duckdb");
        let connection = Connection::open(&no_id).unwrap();
        connection
            .execute_batch("CREATE TABLE games (fingerprint UBIGINT);")
            .unwrap();
        assert!(matches!(
            BatchWriter::new(&connection, &no_id),
            Err(ImportGamesError::DatabaseFailed(_))
        ));

        let wrong_id = dir.path().join("wrong-id.duckdb");
        let connection = open_database(&wrong_id);
        connection
            .execute_batch("ALTER TABLE games ALTER COLUMN id TYPE BLOB;")
            .unwrap();
        let mut writer = BatchWriter::new(&connection, &wrong_id).unwrap();
        let mut stats = ImportStats::default();
        let game = prepared("[White \"A\"]\n\n1. e4 *", 1);
        assert!(matches!(
            writer.write_batch(&[game], &Cancel::new(), &mut stats),
            Err(ImportGamesError::DatabaseFailed(_))
        ));
    }

    #[test]
    fn game_id_boundaries_are_checked() {
        assert_eq!(next_game_id(-1), Ok(1));
        assert!(next_game_id(i64::MAX).is_err());
        assert!(increment_game_id(u32::MAX).is_err());
        assert_eq!(increment_game_id(7), Ok(8));
    }
    #[test]
    fn imported_games_update_the_stored_fold_mode() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("fold-meta.duckdb");
        let connection = open_database(&path);
        let mut stats = ImportStats::default();
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let ascii = prepared("[White \"Alice\"]\n\n1. e4 *", 1);
        writer
            .write_batch(&[ascii], &Cancel::new(), &mut stats)
            .unwrap();
        assert_eq!(stored_fold(&connection), "ascii");
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let strip = prepared("[White \"Müller\"]\n\n1. e4 *", 2);
        writer
            .write_batch(&[strip], &Cancel::new(), &mut stats)
            .unwrap();
        assert_eq!(stored_fold(&connection), "strip");
        let mut writer = BatchWriter::new(&connection, &path).unwrap();
        let full = prepared("[White \"Straße\"]\n\n1. e4 *", 3);
        writer
            .write_batch(&[full], &Cancel::new(), &mut stats)
            .unwrap();
        assert_eq!(stored_fold(&connection), "full");
        let writer = BatchWriter::new(&connection, &path).unwrap();
        assert_eq!(writer.fold_mode, FoldMode::Full);
        assert_eq!(writer.persisted_fold, Some(FoldMode::Full));
        connection
            .execute("DELETE FROM db_info WHERE name = 'search_fold';", [])
            .unwrap();
        let mut legacy = BatchWriter::new(&connection, &path).unwrap();
        assert_eq!(legacy.fold_mode, FoldMode::Full);
        let extra = prepared("[White \"Bob\"]\n\n1. d4 *", 4);
        legacy
            .write_batch(&[extra], &Cancel::new(), &mut stats)
            .unwrap();
        assert_eq!(stored_fold(&connection), "full");
    }

    fn stored_fold(connection: &Connection) -> String {
        connection
            .query_row(
                "SELECT value FROM db_info WHERE name = 'search_fold';",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }
}
