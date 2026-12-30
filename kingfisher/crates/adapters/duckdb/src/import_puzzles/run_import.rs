//! Runs one puzzle CSV import into an atomically published database.

use duckdb::{Config, Connection};
use kingfisher_app::import_puzzles::{
    ImportEvent, ImportJob, ImportProgress, ImportPuzzlesError, ImportPuzzlesPort, ImportSummary,
    InvalidLine,
};
use kingfisher_app::run_jobs::Cancel;

use super::create_target::TargetFile;
use super::describe_schema::{create_schema, map_database};
use super::parse_batch::{ParsedLine, PuzzleRow, parse_batch};
use super::read_csv::{CsvStream, RawCsvRecord, parse_fields};
use super::write_puzzles::PuzzleWriter;

const MAX_RAW_RECORDS: usize = 4096;
const MAX_RAW_BYTES: usize = 4 * 1024 * 1024;
const MAX_INVALID_EVENTS: u64 = 1000;

/// Imports Lichess puzzle CSV files into new DuckDB puzzle databases.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbPuzzleImporter;

impl DuckDbPuzzleImporter {
    /// Creates an importer.
    pub fn new() -> Self {
        Self
    }
}

impl ImportPuzzlesPort for DuckDbPuzzleImporter {
    fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
        run_import(job)
    }
}

fn run_import(job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
    let ImportJob {
        request,
        cancel,
        on_event,
    } = job;
    if cancel.is_cancelled() {
        return Err(ImportPuzzlesError::Cancelled);
    }
    let target = TargetFile::prepare(&request.target)?;
    let mut stream = CsvStream::open(&request.source)?;
    let summary = write_database(&target, &mut stream, cancel, on_event)?;
    if cancel.is_cancelled() {
        return Err(ImportPuzzlesError::Cancelled);
    }
    target.publish()?;
    Ok(summary)
}

fn write_database(
    target: &TargetFile,
    stream: &mut CsvStream,
    cancel: &Cancel,
    on_event: &mut dyn FnMut(ImportEvent),
) -> Result<ImportSummary, ImportPuzzlesError> {
    let path = target.path();
    let config = Config::default()
        .enable_autoload_extension(false)
        .map_err(|error| map_database(path, &error))?;
    let connection =
        Connection::open_with_flags(path, config).map_err(|error| map_database(path, &error))?;
    create_schema(&connection, path)?;
    let mut writer = PuzzleWriter::new(&connection, path);
    let result = import_records(stream, cancel, on_event, &mut writer);
    match result {
        Ok(summary) => {
            if cancel.is_cancelled() {
                return Err(ImportPuzzlesError::Cancelled);
            }
            writer.finish()?;
            if cancel.is_cancelled() {
                return Err(ImportPuzzlesError::Cancelled);
            }
            Ok(summary)
        }
        Err(error) => Err(error),
    }
}

struct RunState<'a> {
    stats: ImportSummary,
    header_checked: bool,
    cancel: &'a Cancel,
    on_event: &'a mut dyn FnMut(ImportEvent),
}

impl RunState<'_> {
    fn report_progress(&mut self) {
        (self.on_event)(ImportEvent::Progress(ImportProgress {
            bytes_read: self.stats.bytes_read,
            puzzles: self.stats.puzzles,
            invalid_lines: self.stats.invalid_lines,
        }));
    }

    fn report_invalid(&mut self, line: &ParsedLine) {
        let Err(reason) = &line.outcome else {
            return;
        };
        self.stats.invalid_lines = self.stats.invalid_lines.saturating_add(1);
        if self.stats.invalid_lines <= MAX_INVALID_EVENTS {
            (self.on_event)(ImportEvent::InvalidLine(InvalidLine {
                line: line.line,
                reason: *reason,
            }));
        }
    }
}

fn import_records(
    stream: &mut CsvStream,
    cancel: &Cancel,
    on_event: &mut dyn FnMut(ImportEvent),
    writer: &mut PuzzleWriter<'_>,
) -> Result<ImportSummary, ImportPuzzlesError> {
    let mut state = RunState {
        stats: ImportSummary::default(),
        header_checked: false,
        cancel,
        on_event,
    };
    let mut batch: Vec<RawCsvRecord> = Vec::new();
    let mut batch_bytes = 0_usize;
    loop {
        if cancel.is_cancelled() {
            state.stats.bytes_read = stream.bytes_read();
            state.report_progress();
            return Err(ImportPuzzlesError::Cancelled);
        }
        let record = match stream.next_record(cancel) {
            Ok(record) => record,
            Err(error) => {
                state.stats.bytes_read = stream.bytes_read();
                state.report_progress();
                return Err(error);
            }
        };
        let Some(record) = record else {
            break;
        };
        if is_blank(&record) || take_header(&mut state, &record) {
            continue;
        }
        batch_bytes = batch_bytes.saturating_add(record.bytes.len());
        batch.push(record);
        if batch.len() >= MAX_RAW_RECORDS || batch_bytes >= MAX_RAW_BYTES {
            flush_batch(&mut state, stream, writer, &mut batch)?;
            batch_bytes = 0;
        }
    }
    flush_batch(&mut state, stream, writer, &mut batch)?;
    state.stats.bytes_read = stream.bytes_read();
    state.report_progress();
    Ok(state.stats)
}

fn flush_batch(
    state: &mut RunState<'_>,
    stream: &CsvStream,
    writer: &mut PuzzleWriter<'_>,
    batch: &mut Vec<RawCsvRecord>,
) -> Result<(), ImportPuzzlesError> {
    if batch.is_empty() {
        state.stats.bytes_read = stream.bytes_read();
        return Ok(());
    }
    let parsed = parse_batch(batch, state.cancel)?;
    batch.clear();
    let mut valid: Vec<PuzzleRow> = Vec::with_capacity(parsed.len());
    for line in parsed {
        let is_valid = line.outcome.is_ok();
        if is_valid {
            if let Ok(row) = &line.outcome {
                valid.push(row.clone());
            }
        } else {
            state.report_invalid(&line);
        }
    }
    writer.write_rows(&valid, state.cancel)?;
    state.stats.puzzles = state.stats.puzzles.saturating_add(valid.len() as u64);
    state.stats.bytes_read = stream.bytes_read();
    state.report_progress();
    Ok(())
}

fn is_blank(record: &RawCsvRecord) -> bool {
    record.bytes.iter().all(|byte| byte.is_ascii_whitespace())
}

fn take_header(state: &mut RunState<'_>, record: &RawCsvRecord) -> bool {
    if state.header_checked {
        return false;
    }
    state.header_checked = true;
    parse_fields(&record.bytes)
        .and_then(|fields| fields.first().cloned())
        .is_some_and(|first| first.trim() == "PuzzleId")
}
