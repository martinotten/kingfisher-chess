//! The DuckDB implementation of the export games port.

use std::path::Path;

use duckdb::{Connection, params};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesPort, ExportJob, GameId, PgnWriter,
};
use kingfisher_domain::game_tree::Outcome;

use super::write_atomically;
use crate::open_database::{OpenError, open_database};
use crate::store_game;

const COLUMNS: &str = "tags, moves, movetext, result";

/// Exports database games with an atomic PGN writer.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbExporter;

impl DuckDbExporter {
    /// Creates an exporter.
    pub fn new() -> Self {
        Self
    }
}

impl ExportGamesPort for DuckDbExporter {
    fn open_writer(&self, target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
        write_atomically::open_writer(target)
    }

    fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
        run_export(job)
    }
}

struct ExportRow {
    tags: Vec<u8>,
    moves: Vec<u8>,
    movetext: Option<String>,
    result: String,
}

fn run_export(job: ExportJob<'_>) -> Result<(), ExportGamesError> {
    if job.cancel.is_cancelled() {
        return Err(ExportGamesError::Cancelled);
    }
    let path = &job.query.database;
    let outcome = open_database(path).map_err(|error| map_open_error(path, &error))?;
    let database = outcome.into_database();
    let connection = database
        .connection()
        .map_err(|error| map_open_error(path, &error))?;
    let ExportJob {
        query,
        cancel,
        write_game,
    } = job;
    match &query.selection {
        kingfisher_app::export_games::ExportSelection::All => {
            export_all(&connection, cancel, write_game)
        }
        kingfisher_app::export_games::ExportSelection::Games(ids) => {
            export_ids(&connection, ids, cancel, write_game)
        }
    }
}

fn export_all(
    connection: &Connection,
    cancel: &kingfisher_app::run_jobs::Cancel,
    write_game: &mut dyn FnMut(&str) -> Result<(), ExportGamesError>,
) -> Result<(), ExportGamesError> {
    let sql = format!("SELECT {COLUMNS} FROM games ORDER BY id;");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| ExportGamesError::Failed(error.to_string()))?;
    let mut rows = statement
        .query([])
        .map_err(|error| ExportGamesError::Failed(error.to_string()))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| ExportGamesError::Failed(error.to_string()))?
    {
        if cancel.is_cancelled() {
            return Err(ExportGamesError::Cancelled);
        }
        let data = read_row(row).map_err(|error| ExportGamesError::Failed(error.to_string()))?;
        emit_row(&data, write_game)?;
    }
    Ok(())
}

fn export_ids(
    connection: &Connection,
    ids: &[GameId],
    cancel: &kingfisher_app::run_jobs::Cancel,
    write_game: &mut dyn FnMut(&str) -> Result<(), ExportGamesError>,
) -> Result<(), ExportGamesError> {
    let sql = format!("SELECT {COLUMNS} FROM games WHERE id = ?;");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| ExportGamesError::Failed(error.to_string()))?;
    for id in ids {
        if cancel.is_cancelled() {
            return Err(ExportGamesError::Cancelled);
        }
        let number = u32::try_from(id.0).map_err(|_| ExportGamesError::GameNotFound(*id))?;
        let result = statement.query_row(params![number], read_row);
        match result {
            Ok(data) => emit_row(&data, write_game)?,
            Err(duckdb::Error::QueryReturnedNoRows) => {
                return Err(ExportGamesError::GameNotFound(*id));
            }
            Err(error) => return Err(ExportGamesError::Failed(error.to_string())),
        }
    }
    Ok(())
}

fn read_row(row: &duckdb::Row<'_>) -> duckdb::Result<ExportRow> {
    Ok(ExportRow {
        tags: row.get(0)?,
        moves: row.get(1)?,
        movetext: row.get(2)?,
        result: row.get(3)?,
    })
}

fn emit_row(
    row: &ExportRow,
    write_game: &mut dyn FnMut(&str) -> Result<(), ExportGamesError>,
) -> Result<(), ExportGamesError> {
    let outcome = Outcome::from_token(row.result.trim()).unwrap_or(Outcome::Unknown);
    let mut pgn =
        store_game::decode_stored_pgn(&row.tags, &row.moves, row.movetext.as_deref(), outcome)
            .map_err(|error| ExportGamesError::Failed(error.to_string()))?;
    pgn.push_str("\n\n");
    write_game(&pgn)
}

pub(crate) fn map_open_error(path: &Path, error: &OpenError) -> ExportGamesError {
    match error {
        OpenError::NotFound(_) => ExportGamesError::DatabaseNotFound(path.to_path_buf()),
        OpenError::NotAFile(_) | OpenError::NotADatabase(_) => {
            ExportGamesError::NotADatabase(path.to_path_buf())
        }
        OpenError::EmptyFile(_) => ExportGamesError::EmptyDatabaseFile(path.to_path_buf()),
        OpenError::OlderFormat(_) | OpenError::InvalidFormat(_) => {
            ExportGamesError::OlderFormat(path.to_path_buf())
        }
        OpenError::Locked(_) => ExportGamesError::Locked(path.to_path_buf()),
        OpenError::ReadOnlyFolder(_) | OpenError::ReadOnly(_) => {
            ExportGamesError::ReadOnlyFolder(path.to_path_buf())
        }
        OpenError::DiskFull(_) => ExportGamesError::DiskFull(path.to_path_buf()),
        OpenError::Failed(_, detail) => ExportGamesError::Failed(detail.clone()),
    }
}
