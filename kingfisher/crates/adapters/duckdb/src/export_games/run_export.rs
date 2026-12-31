//! The DuckDB implementation of the export games port.

use std::path::Path;

use kingfisher_app::export_games::{ExportGamesError, ExportGamesPort, ExportJob, ExportSelection};
use kingfisher_domain::game_tree::Outcome;

use crate::open_database::{OpenError, choose_games, open_database};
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
    let failed = |error: duckdb::Error| ExportGamesError::Failed(error.to_string());
    let chosen = match &query.selection {
        ExportSelection::All => "true",
        ExportSelection::Games(games) => {
            choose_games(&connection, games.iter().map(|game| game.0)).map_err(failed)?
        }
    };
    let sql = format!("SELECT {COLUMNS} FROM games WHERE {chosen} ORDER BY id;");
    let mut statement = connection.prepare(&sql).map_err(failed)?;
    let mut rows = statement.query([]).map_err(failed)?;
    while let Some(row) = rows.next().map_err(failed)? {
        if cancel.is_cancelled() {
            return Err(ExportGamesError::Cancelled);
        }
        emit_row(&read_row(row).map_err(failed)?, write_game)?;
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
