//! Writes parsed batches of games in single transactions with one appender writer.

use std::collections::HashSet;
use std::path::Path;

use duckdb::{Connection, params};
use kingfisher_app::import_games::{ImportGamesError, ImportProgress};
use kingfisher_app::run_jobs::Cancel;

use super::parse_batch::PreparedGame;
use super::read_games::BatchLimits;
use super::run_import::map_database_error;
use crate::open_database::store_schema;
use crate::store_game::StoredGame;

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
            phase: kingfisher_app::import_games::ImportPhase::Reading,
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
    known_fingerprints: HashSet<u64>,
    state: WriterState,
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
        let next_id = next_game_id(max_id)?;
        let known_fingerprints = load_fingerprints(connection, database)?;
        Ok(Self {
            connection,
            database,
            next_id,
            known_fingerprints,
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
        let accepted = self.select_new(games, stats);
        if accepted.is_empty() {
            return Ok(());
        }
        self.connection
            .execute_batch("BEGIN TRANSACTION;")
            .map_err(|error| map_database_error(self.database, &error))?;
        let result = self
            .append_games(&accepted, cancel)
            .and_then(|next_id| self.commit().map(|()| next_id));
        match result {
            Ok(next_id) => {
                self.next_id = next_id;
                for &(_, stored) in &accepted {
                    self.known_fingerprints.insert(stored.fingerprint);
                }
                stats.games = stats.games.saturating_add(accepted.len() as u64);
                Ok(())
            }
            Err(error) => Err(self.abort(error)),
        }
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
