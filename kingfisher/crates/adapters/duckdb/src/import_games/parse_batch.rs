//! Parses one batch of raw games in parallel on the available cores.

use std::num::NonZeroUsize;
use std::thread;

use kingfisher_app::import_games::{DamageKind, ImportGamesError};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::{ParseNoteKind, parse_game};

use super::read_games::RawGame;
use crate::store_game::{self, StoredGame};

const PARALLEL_MIN_GAMES: usize = 16;

#[cfg(test)]
std::thread_local! {
    static FAIL_NEXT_PARSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the next parse batch on this thread fail in tests.
#[cfg(test)]
pub(crate) fn fail_next_parse_for_test() {
    FAIL_NEXT_PARSE.with(|flag| flag.set(true));
}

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
    #[cfg(test)]
    if FAIL_NEXT_PARSE.with(|flag| flag.replace(false)) {
        return Err(ImportGamesError::DatabaseFailed(
            "injected parse failure".to_owned(),
        ));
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
        for (chunk_index, slice) in raw.chunks(chunk).enumerate() {
            let index = first_index.saturating_add((chunk_index * chunk) as u64);
            results.push(scope.spawn(move || parse_chunk(slice, index, cancel)));
        }
        let mut out = Vec::with_capacity(raw.len());
        for handle in results {
            let parsed = handle.join();
            match parsed {
                Ok(Ok(games)) => out.extend(games),
                Ok(Err(error)) => return Err(error),
                Err(_) => {
                    return Err(ImportGamesError::DatabaseFailed(
                        "parser worker panicked".to_owned(),
                    ));
                }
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
    let (stored, damage) = if let Some(stored) = store_game::encode_plain_pgn(&raw.text)
        .map_err(|error| ImportGamesError::DatabaseFailed(error.to_string()))?
    {
        (stored, None)
    } else {
        let parsed = parse_game(&raw.text);
        let damage = parsed.notes.first().map(|note| damage_kind(note.kind));
        let stored = store_game::encode_parsed_tree(&parsed.tree)
            .map_err(|error| ImportGamesError::DatabaseFailed(error.to_string()))?;
        (stored, damage)
    };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import_games::read_games::RawGame;

    fn raw(text: &str) -> RawGame {
        RawGame {
            text: text.to_owned(),
            offset: 0,
            too_large: false,
        }
    }

    #[test]
    fn a_cancelled_batch_is_rejected_before_parsing() {
        let cancel = Cancel::new();
        cancel.cancel();
        let raw = [raw("1. e4 *")];
        assert!(matches!(
            parse_batch(&raw, 1, &cancel),
            Err(ImportGamesError::Cancelled)
        ));
        assert!(matches!(
            parse_chunk(&raw, 1, &cancel),
            Err(ImportGamesError::Cancelled)
        ));
    }

    #[test]
    fn a_parallel_worker_error_is_returned() {
        let cancel = Cancel::new();
        cancel.cancel();
        let raw = [raw("1. e4 *"), raw("1. d4 *")];
        assert!(matches!(
            parse_parallel(&raw, 1, 2, &cancel),
            Err(ImportGamesError::Cancelled)
        ));
    }

    #[test]
    fn oversized_raw_games_become_damage_only() {
        let mut oversized = raw("");
        oversized.too_large = true;
        let cancel = Cancel::new();
        let parsed = parse_batch(&[oversized], 7, &cancel).unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].stored.is_none());
        assert_eq!(parsed[0].index, 7);
        assert_eq!(parsed[0].damage, Some(DamageKind::TooLarge));
    }
}
