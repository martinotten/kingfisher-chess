//! The DuckDB implementation of the import games port.

use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::import_games::{
    Damage, ImportEvent, ImportGamesError, ImportGamesPort, ImportJob, ImportPhase, ImportProgress,
    ImportRequest, ImportSummary,
};
use kingfisher_app::run_jobs::Cancel;

use super::parse_batch::{PreparedGame, parse_batch};
use super::read_games::GameStream;
use super::write_batch::{self, BatchWriter, ImportStats};
use crate::build_index::{IndexError, build_missing};
use crate::open_database::{OpenError, OpenOutcome, open_database};

const MAX_DAMAGE_EVENTS: u64 = 1000;

/// Imports PGN sources into a DuckDB database.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbImporter;

impl DuckDbImporter {
    /// Creates an importer.
    pub fn new() -> Self {
        Self
    }
}

impl ImportGamesPort for DuckDbImporter {
    fn import_games(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportGamesError> {
        run_import(job)
    }
}

fn run_import(job: ImportJob<'_>) -> Result<ImportSummary, ImportGamesError> {
    let ImportJob {
        request,
        cancel,
        on_event,
    } = job;
    let database_path = &request.database;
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
    run_sources(session.connection(), request, cancel, on_event)
}

fn run_sources(
    connection: &Connection,
    request: &ImportRequest,
    cancel: &Cancel,
    on_event: &mut dyn FnMut(ImportEvent),
) -> Result<ImportSummary, ImportGamesError> {
    let mut writer = BatchWriter::new(connection, &request.database)?;
    let mut state = RunState {
        stats: ImportStats {
            bytes_total: total_bytes(&request.sources),
            ..ImportStats::default()
        },
        bytes_done: 0,
        cancel,
        on_event,
    };
    for source in &request.sources {
        if state.cancel.is_cancelled() {
            state.finish_progress();
            return Err(ImportGamesError::Cancelled);
        }
        match run_source(&mut writer, source, &mut state) {
            Ok(bytes) => {
                state.bytes_done = state.bytes_done.saturating_add(bytes);
                state.finish_progress();
            }
            Err(error) => {
                state.finish_progress();
                return Err(error);
            }
        }
    }
    state.report_sorting();
    build_missing(connection, state.cancel)
        .map_err(|error| map_index_error(&request.database, error))?;
    write_batch::checkpoint(connection, &request.database)?;
    state.finish_progress();
    Ok(ImportSummary {
        bytes_read: state.stats.bytes_read,
        games: state.stats.games,
        skipped_games: state.stats.skipped_games,
        damaged_games: state.stats.damaged_games,
    })
}

fn total_bytes(sources: &[PathBuf]) -> u64 {
    sources
        .iter()
        .filter_map(|source| std::fs::metadata(source).ok())
        .map(|metadata| metadata.len())
        .sum()
}

struct RunState<'a> {
    stats: ImportStats,
    bytes_done: u64,
    cancel: &'a Cancel,
    on_event: &'a mut dyn FnMut(ImportEvent),
}

impl RunState<'_> {
    fn finish_progress(&mut self) {
        let progress = self.stats.progress();
        (self.on_event)(ImportEvent::Progress(progress));
    }

    fn sync_bytes(&mut self, stream: &GameStream) {
        self.stats.bytes_read = self.bytes_done.saturating_add(stream.bytes_read());
    }

    fn report_sorting(&mut self) {
        let mut progress: ImportProgress = self.stats.progress();
        progress.phase = ImportPhase::Sorting;
        (self.on_event)(ImportEvent::Progress(progress));
    }

    fn report_damage(&mut self, source: &Path, games: &[PreparedGame]) {
        for game in games {
            let Some(kind) = game.damage else {
                continue;
            };
            self.stats.damaged_games = self.stats.damaged_games.saturating_add(1);
            if self.stats.damaged_games <= MAX_DAMAGE_EVENTS {
                (self.on_event)(ImportEvent::Damaged(Damage {
                    source: source.to_path_buf(),
                    game: game.index,
                    byte_offset: game.offset,
                    kind,
                }));
            }
        }
    }
}

fn run_source(
    writer: &mut BatchWriter<'_>,
    source: &Path,
    state: &mut RunState<'_>,
) -> Result<u64, ImportGamesError> {
    let mut stream = GameStream::new(source)?;
    let mut source_index = 0_u64;
    let limits = write_batch::batch_limits();
    loop {
        if state.cancel.is_cancelled() {
            state.sync_bytes(&stream);
            return Err(ImportGamesError::Cancelled);
        }
        let raw = match stream.next_batch(limits, state.cancel) {
            Ok(raw) => raw,
            Err(error) => {
                state.sync_bytes(&stream);
                return Err(error);
            }
        };
        if raw.is_empty() {
            break;
        }
        let first_index = source_index.saturating_add(1);
        source_index = source_index.saturating_add(raw.len() as u64);
        let prepared = match parse_batch(&raw, first_index, state.cancel) {
            Ok(prepared) => prepared,
            Err(error) => {
                state.sync_bytes(&stream);
                return Err(error);
            }
        };
        state.report_damage(source, &prepared);
        let cancel = state.cancel;
        if let Err(error) = writer.write_batch(&prepared, cancel, &mut state.stats) {
            state.sync_bytes(&stream);
            return Err(error);
        }
        state.sync_bytes(&stream);
        state.finish_progress();
    }
    Ok(stream.bytes_read())
}

pub(crate) fn map_open_error(path: &Path, error: &OpenError) -> ImportGamesError {
    match error {
        OpenError::NotFound(_) => ImportGamesError::DatabaseNotFound(path.to_path_buf()),
        OpenError::NotAFile(_) | OpenError::NotADatabase(_) => {
            ImportGamesError::NotADatabase(path.to_path_buf())
        }
        OpenError::EmptyFile(_) => ImportGamesError::EmptyDatabaseFile(path.to_path_buf()),
        OpenError::OlderFormat(_) | OpenError::InvalidFormat(_) => {
            ImportGamesError::OlderFormat(path.to_path_buf())
        }
        OpenError::Locked(_) => ImportGamesError::Locked(path.to_path_buf()),
        OpenError::ReadOnlyFolder(_) | OpenError::ReadOnly(_) => {
            ImportGamesError::ReadOnlyFolder(path.to_path_buf())
        }
        OpenError::DiskFull(_) => ImportGamesError::DiskFull(path.to_path_buf()),
        OpenError::Failed(_, detail) => ImportGamesError::DatabaseFailed(detail.clone()),
    }
}

fn map_index_error(database: &Path, error: IndexError) -> ImportGamesError {
    match error {
        IndexError::Cancelled => ImportGamesError::Cancelled,
        IndexError::Failed(text) => map_database_text(database, text),
    }
}

pub(crate) fn map_database_error(database: &Path, error: &duckdb::Error) -> ImportGamesError {
    map_database_text(database, error.to_string())
}

fn map_database_text(database: &Path, text: String) -> ImportGamesError {
    let mapped = crate::open_database::check_source::map_engine_error(database, &text);
    match mapped {
        OpenError::DiskFull(_) => ImportGamesError::DiskFull(database.to_path_buf()),
        OpenError::Locked(_) => ImportGamesError::Locked(database.to_path_buf()),
        OpenError::ReadOnlyFolder(_) => ImportGamesError::ReadOnlyFolder(database.to_path_buf()),
        _ => ImportGamesError::DatabaseFailed(text),
    }
}
