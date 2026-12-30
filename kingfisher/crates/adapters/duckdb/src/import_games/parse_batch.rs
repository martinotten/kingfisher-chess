//! Parses one batch of raw games in parallel on the available cores.

use std::num::NonZeroUsize;
use std::thread;

use kingfisher_app::import_games::{DamageKind, ImportGamesError};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::{ParseNoteKind, parse_game};

use super::read_games::RawGame;
use crate::store_game::{self, StoredGame};

const PARALLEL_MIN_GAMES: usize = 16;

/// One parsed game together with its source place and damage.
pub(crate) struct PreparedGame {
    pub(crate) stored: Option<StoredGame>,
    pub(crate) offset: u64,
    pub(crate) index: u64,
    pub(crate) damage: Option<DamageKind>,
}

/// Parses every game of one batch, keeping the source order.
pub(crate) fn parse_batch(
    raw: &[RawGame],
    first_index: u64,
    cancel: &Cancel,
) -> Result<Vec<PreparedGame>, ImportGamesError> {
    if cancel.is_cancelled() {
        return Err(ImportGamesError::Cancelled);
    }
    let workers = worker_count();
    if workers <= 1 || raw.len() < PARALLEL_MIN_GAMES {
        return parse_chunk(raw, first_index, cancel);
    }
    parse_parallel(raw, first_index, workers, cancel)
}

fn worker_count() -> usize {
    thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(8)
}

fn parse_parallel(
    raw: &[RawGame],
    first_index: u64,
    workers: usize,
    cancel: &Cancel,
) -> Result<Vec<PreparedGame>, ImportGamesError> {
    let chunk = raw.len().div_ceil(workers);
    thread::scope(|scope| {
        let mut results = Vec::new();
        for start in (0..raw.len()).step_by(chunk) {
            let end = start.saturating_add(chunk).min(raw.len());
            let Some(slice) = raw.get(start..end) else {
                continue;
            };
            let index = first_index.saturating_add(start as u64);
            results.push(scope.spawn(move || parse_chunk(slice, index, cancel)));
        }
        let mut out = Vec::with_capacity(raw.len());
        for handle in results {
            let parsed = handle.join();
            match parsed {
                Ok(Ok(games)) => out.extend(games),
                Ok(Err(error)) => return Err(error),
                Err(_) => return Err(ImportGamesError::DatabaseFailed),
            }
        }
        Ok(out)
    })
}

fn parse_chunk(
    raw: &[RawGame],
    first_index: u64,
    cancel: &Cancel,
) -> Result<Vec<PreparedGame>, ImportGamesError> {
    let mut out = Vec::with_capacity(raw.len());
    for (offset, game) in raw.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let index = first_index.saturating_add(offset as u64);
        out.push(prepare_game(game, index)?);
    }
    Ok(out)
}

fn prepare_game(raw: &RawGame, index: u64) -> Result<PreparedGame, ImportGamesError> {
    if raw.too_large {
        return Ok(PreparedGame {
            stored: None,
            offset: raw.offset,
            index,
            damage: Some(DamageKind::TooLarge),
        });
    }
    let parsed = parse_game(&raw.text);
    let damage = parsed.notes.first().map(|note| damage_kind(note.kind));
    let stored = store_game::encode_parsed_tree(&parsed.tree)
        .map_err(|_| ImportGamesError::DatabaseFailed)?;
    Ok(PreparedGame {
        stored: Some(stored),
        offset: raw.offset,
        index,
        damage,
    })
}

fn damage_kind(kind: ParseNoteKind) -> DamageKind {
    match kind {
        ParseNoteKind::InvalidFen => DamageKind::InvalidFen,
        ParseNoteKind::UnsupportedVariant => DamageKind::UnsupportedVariant,
        ParseNoteKind::IllegalMove => DamageKind::IllegalMove,
        ParseNoteKind::UnterminatedComment => DamageKind::UnterminatedComment,
    }
}
