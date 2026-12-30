//! Writes parsed batches in single transactions with one appender writer.

use std::collections::HashSet;
use std::path::Path;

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

/// Writes batches to one open writable connection.
pub(crate) struct BatchWriter<'a> {
    connection: &'a Connection,
    database: &'a Path,
    next_id: u32,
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
        Ok(Self {
            connection,
            database,
            next_id,
        })
    }

    pub(crate) fn write_batch(
        &mut self,
        games: &[PreparedGame],
        cancel: &Cancel,
        stats: &mut ImportStats,
    ) -> Result<(), ImportGamesError> {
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
        let result = self.append_accepted(&accepted, cancel);
        match result {
            Ok(next_id) => {
                self.commit()?;
                self.next_id = next_id;
                stats.games = stats.games.saturating_add(accepted.len() as u64);
                Ok(())
            }
            Err(error) => {
                self.rollback();
                Err(error)
            }
        }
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
            let fingerprint = game.stored.fingerprint;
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
        let mut statement = self
            .connection
            .prepare("SELECT EXISTS(SELECT 1 FROM games WHERE fingerprint = ? LIMIT 1);")
            .map_err(|error| map_database_error(self.database, &error))?;
        let mut unique = HashSet::new();
        let mut existing = HashSet::new();
        for game in games {
            let fingerprint = game.stored.fingerprint;
            if !unique.insert(fingerprint) {
                continue;
            }
            let found: bool = statement
                .query_row(params![fingerprint], |row| row.get(0))
                .map_err(|error| map_database_error(self.database, &error))?;
            if found {
                existing.insert(fingerprint);
            }
        }
        Ok(existing)
    }

    fn append_accepted(
        &self,
        accepted: &[&PreparedGame],
        cancel: &Cancel,
    ) -> Result<u32, ImportGamesError> {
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
        let mut positions = store_schema::position_appender(self.connection)
            .map_err(|error| map_database_error(self.database, &error))?;
        for (id, game) in assignments {
            for position in &game.stored.positions {
                check_cancel(cancel)?;
                positions
                    .append_row((position.hash, id, position.next_move))
                    .map_err(|error| map_database_error(self.database, &error))?;
            }
        }
        positions
            .flush()
            .map_err(|error| map_database_error(self.database, &error))?;
        Ok(next_id)
    }

    fn commit(&self) -> Result<(), ImportGamesError> {
        self.connection
            .execute_batch("COMMIT;")
            .map_err(|error| map_database_error(self.database, &error))
    }

    fn rollback(&self) {
        drop(self.connection.execute_batch("ROLLBACK;"));
    }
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
    let stored = &game.stored;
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
             COMMIT;",
        )
        .map_err(|error| {
            drop(connection.execute_batch("ROLLBACK;"));
            map_database_error(database, &error)
        })?;
    if cancel.is_cancelled() {
        return Err(ImportGamesError::Cancelled);
    }
    Ok(())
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
