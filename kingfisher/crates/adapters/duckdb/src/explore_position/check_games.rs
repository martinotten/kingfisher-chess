//! Confirms candidate games by replaying their moves.

use kingfisher_app::explore_position::ExplorePositionError;
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Step;
use shakmaty::Chess;

use super::collect_stats::GameOutcome;
use crate::store_game::{StoredRow, walk_stored_row};

pub(crate) struct CandidateGame {
    pub(crate) id: u32,
    pub(crate) stored: StoredRow,
}

pub(crate) fn confirm_candidate(
    candidate: &CandidateGame,
    target: &Chess,
) -> Result<Option<GameOutcome>, ExplorePositionError> {
    let mut next_move = None;
    let found = walk_stored_row(&candidate.stored, |position, next, _ply| {
        if position != target {
            return false;
        }
        next_move = match next {
            Some(Step::Move(chess_move)) => Some(*chess_move),
            _ => None,
        };
        true
    })
    .map_err(|error| ExplorePositionError::DatabaseFailed(error.to_string()))?;
    if found.is_none() {
        return Ok(None);
    }
    Ok(Some(GameOutcome {
        result: candidate.stored.columns.outcome,
        white_rating: candidate.stored.columns.white_rating,
        black_rating: candidate.stored.columns.black_rating,
        date_key: candidate.stored.columns.date_key,
        next_move,
    }))
}

pub(crate) fn confirm_chunk(
    chunk: &[CandidateGame],
    target: &Chess,
    cancel: &Cancel,
) -> Result<Vec<Option<GameOutcome>>, ExplorePositionError> {
    let workers = std::thread::available_parallelism().map_or(1, |value| value.get().min(8));
    if workers <= 1 || chunk.len() < 32 {
        return confirm_slice(chunk, target, cancel);
    }
    let part = chunk.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for slice in chunk.chunks(part) {
            handles.push(scope.spawn(|| {
                let child = cancel.child();
                confirm_slice(slice, target, &child)
            }));
        }
        let mut output = Vec::new();
        for handle in handles {
            match handle.join() {
                Ok(result) => output.extend(result?),
                Err(_) => {
                    return Err(ExplorePositionError::DatabaseFailed(
                        "position replay worker panicked".to_owned(),
                    ));
                }
            }
        }
        Ok(output)
    })
}

fn confirm_slice(
    slice: &[CandidateGame],
    target: &Chess,
    cancel: &Cancel,
) -> Result<Vec<Option<GameOutcome>>, ExplorePositionError> {
    let mut output = Vec::with_capacity(slice.len());
    for candidate in slice {
        if cancel.is_cancelled() {
            return Err(ExplorePositionError::Cancelled);
        }
        output.push(confirm_candidate(candidate, target)?);
    }
    Ok(output)
}
