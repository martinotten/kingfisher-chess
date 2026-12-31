//! Parses batches of raw CSV lines in parallel into puzzle rows or errors.

use std::num::NonZeroUsize;
use std::str::FromStr;
use std::thread;

use kingfisher_app::import_puzzles::{ImportPuzzlesError, InvalidLineReason};
use kingfisher_app::run_jobs::Cancel;
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Position};

use super::read_csv::{RawCsvRecord, parse_fields};

const PARALLEL_MIN_RECORDS: usize = 16;
/// Everything up to the themes. Lichess appends further columns from time to
/// time, such as `DailyDate`; they must not make the list unreadable.
const USED_COLUMNS: usize = 8;

/// One valid puzzle parsed from a CSV line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PuzzleRow {
    pub(crate) key: String,
    pub(crate) fen: String,
    pub(crate) moves: String,
    pub(crate) rating: u16,
    pub(crate) rating_deviation: u16,
    pub(crate) popularity: i32,
    pub(crate) nb_plays: u32,
    pub(crate) themes: Vec<String>,
}

/// The parsing outcome of one CSV line.
pub(crate) struct ParsedLine {
    pub(crate) line: u64,
    pub(crate) outcome: Result<PuzzleRow, InvalidLineReason>,
}

/// Parses the next batch of records, keeping their order and line numbers.
pub(crate) fn parse_batch(
    raw: &[RawCsvRecord],
    cancel: &Cancel,
) -> Result<Vec<ParsedLine>, ImportPuzzlesError> {
    if cancel.is_cancelled() {
        return Err(ImportPuzzlesError::Cancelled);
    }
    let workers = worker_count();
    if workers <= 1 || raw.len() < PARALLEL_MIN_RECORDS {
        return parse_chunk(raw, cancel);
    }
    parse_parallel(raw, workers, cancel)
}

fn worker_count() -> usize {
    thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(8)
}

pub(crate) fn parse_parallel(
    raw: &[RawCsvRecord],
    workers: usize,
    cancel: &Cancel,
) -> Result<Vec<ParsedLine>, ImportPuzzlesError> {
    let chunk = raw.len().div_ceil(workers);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for slice in raw.chunks(chunk) {
            handles.push(scope.spawn(move || parse_chunk(slice, cancel)));
        }
        let mut out = Vec::with_capacity(raw.len());
        for handle in handles {
            match handle.join() {
                Ok(Ok(lines)) => out.extend(lines),
                Ok(Err(error)) => return Err(error),
                Err(_) => {
                    return Err(ImportPuzzlesError::DatabaseFailed(
                        "puzzle parser worker panicked".to_owned(),
                    ));
                }
            }
        }
        Ok(out)
    })
}

pub(crate) fn parse_chunk(
    raw: &[RawCsvRecord],
    cancel: &Cancel,
) -> Result<Vec<ParsedLine>, ImportPuzzlesError> {
    let mut out = Vec::with_capacity(raw.len());
    for record in raw {
        if cancel.is_cancelled() {
            return Err(ImportPuzzlesError::Cancelled);
        }
        out.push(ParsedLine {
            line: record.line,
            outcome: parse_record(&record.bytes),
        });
    }
    Ok(out)
}

/// Parses and validates one CSV record.
pub(crate) fn parse_record(bytes: &[u8]) -> Result<PuzzleRow, InvalidLineReason> {
    let fields = parse_fields(bytes).ok_or(InvalidLineReason::BadLine)?;
    if fields.len() < USED_COLUMNS {
        return Err(InvalidLineReason::BadLine);
    }
    let key = field(&fields, 0).trim();
    if key.is_empty() {
        return Err(InvalidLineReason::BadLine);
    }
    let rating = parse_u16(field(&fields, 3))?;
    let rating_deviation = parse_u16(field(&fields, 4))?;
    let popularity = field(&fields, 5)
        .trim()
        .parse::<i32>()
        .map_err(|_| InvalidLineReason::BadNumber)?;
    let nb_plays = field(&fields, 6)
        .trim()
        .parse::<u32>()
        .map_err(|_| InvalidLineReason::BadNumber)?;
    let fen = field(&fields, 1).trim().to_owned();
    let moves = field(&fields, 2).trim().to_owned();
    validate_line(&fen, &moves)?;
    let themes = themes_of(field(&fields, 7));
    Ok(PuzzleRow {
        key: key.to_owned(),
        fen,
        moves,
        rating,
        rating_deviation,
        popularity,
        nb_plays,
        themes,
    })
}

fn field(fields: &[String], index: usize) -> &str {
    fields.get(index).map(String::as_str).unwrap_or_default()
}

fn parse_u16(text: &str) -> Result<u16, InvalidLineReason> {
    text.trim()
        .parse::<u16>()
        .map_err(|_| InvalidLineReason::BadNumber)
}

fn themes_of(text: &str) -> Vec<String> {
    let mut themes = Vec::new();
    for theme in text.split_whitespace() {
        if !themes.iter().any(|present| present == theme) {
            themes.push(theme.to_owned());
        }
    }
    themes
}

fn validate_line(fen: &str, moves: &str) -> Result<(), InvalidLineReason> {
    let parsed = Fen::from_str(fen).map_err(|_| InvalidLineReason::BrokenFen)?;
    let mode = CastlingMode::detect(parsed.as_setup());
    let mut position = parsed
        .into_position::<Chess>(mode)
        .map_err(|_| InvalidLineReason::BrokenFen)?;
    let tokens: Vec<&str> = moves.split_whitespace().collect();
    if tokens.len() < 2 {
        return Err(InvalidLineReason::TooFewMoves);
    }
    for token in tokens {
        let uci =
            UciMove::from_ascii(token.as_bytes()).map_err(|_| InvalidLineReason::IllegalMove)?;
        let mv = uci
            .to_move(&position)
            .map_err(|_| InvalidLineReason::IllegalMove)?;
        position = position
            .clone()
            .play(mv)
            .map_err(|_| InvalidLineReason::IllegalMove)?;
    }
    Ok(())
}
