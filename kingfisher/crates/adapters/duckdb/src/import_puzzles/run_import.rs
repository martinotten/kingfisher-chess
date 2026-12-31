//! Runs one puzzle CSV import into an atomically published database.

use duckdb::{Config, Connection};
use kingfisher_app::import_puzzles::{
    ImportEvent, ImportJob, ImportProgress, ImportPuzzlesError, ImportPuzzlesPort, ImportSummary,
    InvalidLine, InvalidLineReason,
};
use kingfisher_app::run_jobs::Cancel;

use super::create_target::TargetFile;
use super::describe_schema::{MapDatabase, create_schema};
use super::parse_batch::{PuzzleRow, parse_batch};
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
        source,
        target,
        cancel,
        on_event,
    } = job;
    if cancel.is_cancelled() {
        return Err(ImportPuzzlesError::Cancelled);
    }
    let target = TargetFile::prepare(target)?;
    let mut stream = CsvStream::open(source)?;
    let summary = write_database(&target, &mut stream, cancel, on_event)?;
    if cancel.is_cancelled() {
        return Err(ImportPuzzlesError::Cancelled);
    }
    if summary.puzzles == 0 {
        return Err(ImportPuzzlesError::NoPuzzles(source.to_path_buf()));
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
        .or_database_error(path)?;
    let connection = Connection::open_with_flags(path, config).or_database_error(path)?;
    create_schema(&connection, path)?;
    let mut writer = PuzzleWriter::new(&connection, path);
    let summary = import_records(stream, cancel, on_event, &mut writer)?;
    writer.finish()?;
    Ok(summary)
}

struct RunState<'a> {
    source_bytes: u64,
    stats: ImportSummary,
    header_checked: bool,
    cancel: &'a Cancel,
    on_event: &'a mut dyn FnMut(ImportEvent),
}

impl RunState<'_> {
    fn report_progress(&mut self) {
        (self.on_event)(ImportEvent::Progress(ImportProgress {
            bytes_read: self.stats.bytes_read,
            source_bytes: self.source_bytes,
            puzzles: self.stats.puzzles,
            invalid_lines: self.stats.invalid_lines,
        }));
    }

    fn report_invalid(&mut self, line: u64, reason: InvalidLineReason) {
        self.stats.invalid_lines = self.stats.invalid_lines.saturating_add(1);
        if self.stats.invalid_lines <= MAX_INVALID_EVENTS {
            (self.on_event)(ImportEvent::InvalidLine(InvalidLine { line, reason }));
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
        source_bytes: stream.source_bytes(),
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
        match line.outcome {
            Ok(row) => valid.push(row),
            Err(reason) => state.report_invalid(line.line, reason),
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
