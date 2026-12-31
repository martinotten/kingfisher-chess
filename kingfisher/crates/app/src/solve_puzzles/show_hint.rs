//! Hints, revealing the solution and replaying the current puzzle.

use std::time::Duration;

use shakmaty::Position;

use super::describe_session::{
    Attempt, HintStep, PlayedMove, PuzzleOutcome, PuzzleSession, PuzzleState, attempt_from_start,
    canonical_uci,
};
use super::error::SolvePuzzlesError;

/// Advances the hint one step: piece, target, then the solution.
///
/// # Errors
///
/// Returns [`SolvePuzzlesError::NotWaiting`] when the puzzle is not waiting.
pub(super) fn use_hint(
    session: &mut PuzzleSession,
    elapsed: Duration,
) -> Result<HintStep, SolvePuzzlesError> {
    let PuzzleState::Waiting(attempt) = &session.state else {
        return Err(SolvePuzzlesError::NotWaiting);
    };
    let mut next = attempt.clone();
    match next.hint {
        HintStep::None => {
            next.hint = HintStep::Piece;
            next.helped = true;
            session.state = PuzzleState::Waiting(next);
            Ok(HintStep::Piece)
        }
        HintStep::Piece => {
            next.hint = HintStep::Target;
            session.state = PuzzleState::Waiting(next);
            Ok(HintStep::Target)
        }
        HintStep::Target | HintStep::Solution => {
            let revealed = reveal_attempt(next)?;
            session.record_result(revealed.puzzle.clone(), PuzzleOutcome::Failed, elapsed);
            session.state = PuzzleState::Failed(revealed);
            Ok(HintStep::Solution)
        }
    }
}

/// Shows the whole solution and marks the puzzle failed.
///
/// # Errors
///
/// Returns [`SolvePuzzlesError::NotWaiting`] when there is no open attempt to
/// reveal; a solved or ended puzzle keeps its state.
pub(super) fn reveal_solution(
    session: &mut PuzzleSession,
    elapsed: Duration,
) -> Result<(), SolvePuzzlesError> {
    match &session.state {
        PuzzleState::Waiting(attempt) => {
            let revealed = reveal_attempt(attempt.clone())?;
            session.record_result(revealed.puzzle.clone(), PuzzleOutcome::Failed, elapsed);
            session.state = PuzzleState::Failed(revealed);
            Ok(())
        }
        PuzzleState::Failed(attempt) => {
            let revealed = reveal_attempt(attempt.clone())?;
            session.state = PuzzleState::Failed(revealed);
            Ok(())
        }
        PuzzleState::Solved(_) | PuzzleState::Ended(_) => Err(SolvePuzzlesError::NotWaiting),
    }
}

/// Restarts the current puzzle from its first opponent move. Recorded results
/// stay unchanged.
///
/// # Errors
///
/// Returns [`SolvePuzzlesError::NoPuzzle`] when no puzzle is active.
pub(super) fn replay(session: &mut PuzzleSession) -> Result<(), SolvePuzzlesError> {
    let Some(attempt) = session.state.attempt() else {
        return Err(SolvePuzzlesError::NoPuzzle);
    };
    let puzzle = attempt.puzzle.clone();
    let line = attempt.line.clone();
    let restarted = attempt_from_start(puzzle, line).ok_or(SolvePuzzlesError::InvalidPuzzle)?;
    session.state = PuzzleState::Waiting(restarted);
    Ok(())
}

fn reveal_attempt(mut attempt: Attempt) -> Result<Attempt, SolvePuzzlesError> {
    let line = attempt.line.clone();
    let mut position = line.start_position().clone();
    let mut played = Vec::with_capacity(line.len());
    for index in 0..line.len() {
        let mv = line
            .move_at(index)
            .ok_or(SolvePuzzlesError::InvalidPuzzle)?;
        position = position
            .clone()
            .play(mv)
            .map_err(|_| SolvePuzzlesError::InvalidPuzzle)?;
        played.push(PlayedMove {
            uci: canonical_uci(mv),
        });
    }
    attempt.position = position;
    attempt.played = played;
    attempt.hint = HintStep::Solution;
    Ok(attempt)
}
