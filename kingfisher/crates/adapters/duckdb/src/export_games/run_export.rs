//! The DuckDB implementation of the export games port.

use std::path::Path;

use duckdb::{Connection, params};
use kingfisher_app::export_games::{ExportGamesError, ExportGamesPort, ExportJob, GameId};
use kingfisher_domain::game_tree::Outcome;

use crate::open_database::{OpenError, open_database};
use crate::store_game::{StoredColumns, StoredRow};

const COLUMNS: &str = "white, white_rating, white_title, black, black_rating, black_title, \
event, site, round, date, date_key, time_control, start_fen, moves, tag_names, tag_values, \
movetext, result";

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
    fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
        run_export(job)
    }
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

fn read_row(row: &duckdb::Row<'_>) -> duckdb::Result<StoredRow> {
    let result: String = row.get(17)?;
    let outcome = Outcome::from_token(result.trim()).unwrap_or(Outcome::Unknown);
    let columns = StoredColumns {
        white: row.get(0)?,
        white_rating: row.get(1)?,
        white_title: row.get(2)?,
        black: row.get(3)?,
        black_rating: row.get(4)?,
        black_title: row.get(5)?,
        event: row.get(6)?,
        site: row.get(7)?,
        round: row.get(8)?,
        date: row.get(9)?,
        date_key: row.get(10)?,
        time_control: row.get(11)?,
        start_fen: row.get(12)?,
        outcome,
    };
    Ok(StoredRow {
        columns,
        moves: row.get(13)?,
        tag_names: row.get(14)?,
        tag_values: row.get(15)?,
        movetext: row.get(16)?,
    })
}

fn emit_row(
    row: &StoredRow,
    write_game: &mut dyn FnMut(&str) -> Result<(), ExportGamesError>,
) -> Result<(), ExportGamesError> {
    let mut pgn = row
        .to_pgn()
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
