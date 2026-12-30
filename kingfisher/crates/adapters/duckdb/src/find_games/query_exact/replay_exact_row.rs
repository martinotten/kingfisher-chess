//! Confirms exact candidates by replaying their moves.

use std::sync::atomic::{AtomicU64, Ordering};

use kingfisher_app::find_games::FindGamesError;
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;

use super::super::query_page::database_error;
use super::super::replay_fields::ReplayFieldsOwned;
use super::ExactContext;
use crate::store_game::{ReplayFields, walk_replay_fields};

impl ExactContext<'_> {
    pub(super) fn confirm_row(&self, row: &duckdb::Row<'_>) -> Result<Option<u32>, FindGamesError> {
        let replay = ReplayFieldsOwned::read(row, 15).map_err(database_error)?;
        self.confirm_replay(&replay)
    }

    pub(super) fn confirm_replay(
        &self,
        replay: &ReplayFieldsOwned,
    ) -> Result<Option<u32>, FindGamesError> {
        confirm_fields(replay.borrow(), self.target)
    }
}

fn confirm_fields(fields: ReplayFields<'_>, target: &Chess) -> Result<Option<u32>, FindGamesError> {
    let mut matched = None;
    walk_replay_fields(fields, |position, _, ply| {
        if position == target {
            matched = Some(ply);
            true
        } else {
            false
        }
    })
    .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    Ok(matched)
}

pub(super) fn count_matching_chunk(
    target: &Chess,
    chunk: &[ReplayFieldsOwned],
    cancel: &Cancel,
) -> Result<u64, FindGamesError> {
    let workers = std::thread::available_parallelism().map_or(1, |value| value.get().min(8));
    if workers <= 1 || chunk.len() < 32 {
        return count_slice(target, chunk, cancel);
    }
    let part = chunk.len().div_ceil(workers);
    let count = AtomicU64::new(0);
    std::thread::scope(|scope| -> Result<(), FindGamesError> {
        let mut handles = Vec::new();
        for slice in chunk.chunks(part) {
            let child = cancel.child();
            let count = &count;
            handles.push(scope.spawn(move || -> Result<(), FindGamesError> {
                let found = count_slice(target, slice, &child)?;
                count.fetch_add(found, Ordering::Relaxed);
                Ok(())
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(result) => result?,
                Err(_) => {
                    return Err(FindGamesError::DatabaseFailed(
                        "exact worker panicked".to_owned(),
                    ));
                }
            }
        }
        Ok(())
    })?;
    Ok(count.load(Ordering::Relaxed))
}

fn count_slice(
    target: &Chess,
    chunk: &[ReplayFieldsOwned],
    cancel: &Cancel,
) -> Result<u64, FindGamesError> {
    let mut matched = 0_u64;
    for replay in chunk {
        if cancel.is_cancelled() {
            return Err(FindGamesError::Cancelled);
        }
        if confirm_fields(replay.borrow(), target)?.is_some() {
            matched = matched.saturating_add(1);
        }
    }
    Ok(matched)
}
