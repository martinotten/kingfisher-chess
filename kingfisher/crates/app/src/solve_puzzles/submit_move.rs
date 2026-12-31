//! Judges and applies the player's move in a waiting puzzle.

use std::time::Duration;

use kingfisher_domain::solve_puzzles::{MoveJudgement, judge_move, parse_move};
use shakmaty::Position;

use super::describe_session::{
    Attempt, MoveResult, PuzzleOutcome, PuzzleSession, PuzzleState, canonical_uci, solved_outcome,
};
use super::error::SolvePuzzlesError;

/// Submits one legal move in UCI notation.
///
/// # Errors
///
/// Returns [`SolvePuzzlesError::NotWaiting`] when the puzzle is finished and
/// [`SolvePuzzlesError::IllegalMove`] when the text is not a legal move.
pub(super) fn submit_move(
    session: &mut PuzzleSession,
    uci: &str,
    elapsed: Duration,
) -> Result<MoveResult, SolvePuzzlesError> {
    let PuzzleState::Waiting(attempt) = &session.state else {
        return Err(SolvePuzzlesError::NotWaiting);
    };
    let mv = parse_move(&attempt.position, uci).ok_or(SolvePuzzlesError::IllegalMove)?;
    let expected = attempt.line.move_at(attempt.played.len());
    let judgement = judge_move(&attempt.position, expected, mv);
    let next_position = attempt
        .position
        .clone()
        .play(mv)
        .map_err(|_| SolvePuzzlesError::IllegalMove)?;
    let mut next = attempt.clone();
    next.position = next_position;
    next.played.push(super::describe_session::PlayedMove {
        uci: canonical_uci(mv),
    });
    next.hint = super::describe_session::HintStep::None;
    next.retrying = false;
    match judgement {
        MoveJudgement::Wrong => {
            session.record_result(next.puzzle.clone(), PuzzleOutcome::Failed, elapsed);
            session.state = PuzzleState::Failed(next);
            Ok(MoveResult::Wrong)
        }
        MoveJudgement::Correct { checkmate } => finish_correct(session, next, checkmate, elapsed),
    }
}

fn finish_correct(
    session: &mut PuzzleSession,
    mut attempt: Attempt,
    checkmate: bool,
    elapsed: Duration,
) -> Result<MoveResult, SolvePuzzlesError> {
    let finished = checkmate || attempt.played.len() >= attempt.line.len();
    if finished {
        finish_solved(session, attempt, elapsed);
        return Ok(MoveResult::Correct { finished: true });
    }
    let reply_index = attempt.played.len();
    let reply = attempt
        .line
        .move_at(reply_index)
        .ok_or(SolvePuzzlesError::InvalidPuzzle)?;
    let position = attempt
        .position
        .clone()
        .play(reply)
        .map_err(|_| SolvePuzzlesError::InvalidPuzzle)?;
    attempt.position = position;
    attempt.played.push(super::describe_session::PlayedMove {
        uci: canonical_uci(reply),
    });
    if attempt.played.len() >= attempt.line.len() {
        finish_solved(session, attempt, elapsed);
        return Ok(MoveResult::Correct { finished: true });
    }
    session.state = PuzzleState::Waiting(attempt);
    Ok(MoveResult::Correct { finished: false })
}

fn finish_solved(session: &mut PuzzleSession, attempt: Attempt, elapsed: Duration) {
    let outcome = solved_outcome(&attempt);
    session.record_result(attempt.puzzle.clone(), outcome, elapsed);
    session.state = PuzzleState::Solved(attempt);
}
