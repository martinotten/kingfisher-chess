//! The versioned JSON shape of a stored puzzle session.

use std::collections::BTreeMap;
use std::sync::Arc;

use kingfisher_domain::solve_puzzles::PuzzleLine;
use serde::{Deserialize, Serialize};
use shakmaty::Position;

use super::describe_filter::PuzzleFilter;
use super::describe_progress::{PuzzleProgress, PuzzleResultRecord};
use super::describe_puzzle::{Puzzle, PuzzleId};
use super::describe_session::{
    Attempt, EndReason, HintStep, PlayedMove, PuzzleOutcome, PuzzleSession, PuzzleState,
    canonical_uci,
};
use super::error::SolvePuzzlesError;
use kingfisher_domain::solve_puzzles::parse_move;

/// Format version of the session file written by this build.
pub const SESSION_FORMAT_VERSION: u64 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredSession {
    version: u64,
    seed: u64,
    cursor: u64,
    filter: PuzzleFilter,
    results: BTreeMap<PuzzleId, PuzzleOutcome>,
    state: StoredState,
    #[serde(default, skip_serializing_if = "PuzzleProgress::is_empty")]
    progress: PuzzleProgress,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    history: Vec<PuzzleResultRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StoredState {
    Ended {
        reason: EndReason,
    },
    Waiting {
        puzzle: Puzzle,
        played: Vec<String>,
        hint: HintStep,
        helped: bool,
    },
    Solved {
        puzzle: Puzzle,
        played: Vec<String>,
        helped: bool,
    },
    Failed {
        puzzle: Puzzle,
        played: Vec<String>,
        hint: HintStep,
        helped: bool,
    },
}

/// Parsed session file content.
pub(super) enum ParsedSession {
    Valid(Box<PuzzleSession>),
    Newer(u64),
    Unreadable,
}

/// Encodes a session as compact JSON with a trailing newline.
///
/// # Errors
///
/// Returns an encoding error when the session cannot be serialized.
pub fn encode_session(session: &PuzzleSession) -> Result<Vec<u8>, SolvePuzzlesError> {
    let stored = to_stored(session);
    let mut bytes = serde_json::to_vec(&stored)
        .map_err(|error| SolvePuzzlesError::SessionFailed(error.to_string()))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Reads the version first so a newer layout is never treated as damaged.
pub(super) fn parse_session(bytes: &[u8]) -> ParsedSession {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return ParsedSession::Unreadable;
    };
    let Some(version) = value.get("version").and_then(serde_json::Value::as_u64) else {
        return ParsedSession::Unreadable;
    };
    if version > SESSION_FORMAT_VERSION {
        return ParsedSession::Newer(version);
    }
    if version != SESSION_FORMAT_VERSION {
        return ParsedSession::Unreadable;
    }
    let Ok(stored) = serde_json::from_value::<StoredSession>(value) else {
        return ParsedSession::Unreadable;
    };
    if !stored.filter.is_valid() {
        return ParsedSession::Unreadable;
    }
    match from_stored(stored) {
        Some(session) => ParsedSession::Valid(Box::new(session)),
        None => ParsedSession::Unreadable,
    }
}

fn to_stored(session: &PuzzleSession) -> StoredSession {
    let state = match &session.state {
        PuzzleState::Ended(reason) => StoredState::Ended { reason: *reason },
        PuzzleState::Waiting(attempt) => StoredState::Waiting {
            puzzle: attempt.puzzle.clone(),
            played: played_texts(attempt),
            hint: attempt.hint,
            helped: attempt.helped,
        },
        PuzzleState::Solved(attempt) => StoredState::Solved {
            puzzle: attempt.puzzle.clone(),
            played: played_texts(attempt),
            helped: attempt.helped,
        },
        PuzzleState::Failed(attempt) => StoredState::Failed {
            puzzle: attempt.puzzle.clone(),
            played: played_texts(attempt),
            hint: attempt.hint,
            helped: attempt.helped,
        },
    };
    StoredSession {
        version: SESSION_FORMAT_VERSION,
        seed: session.seed,
        cursor: session.cursor,
        filter: session.filter.clone(),
        results: session.results.clone(),
        state,
        progress: session.progress,
        history: session.history.clone(),
    }
}

fn played_texts(attempt: &Attempt) -> Vec<String> {
    attempt.played.iter().map(|item| item.uci.clone()).collect()
}

fn from_stored(stored: StoredSession) -> Option<PuzzleSession> {
    let state = match stored.state {
        StoredState::Ended { reason } => PuzzleState::Ended(reason),
        StoredState::Waiting {
            puzzle,
            played,
            hint,
            helped,
        } => {
            let attempt = restore_attempt(puzzle, &played, hint, helped)?;
            if attempt.played.len() >= attempt.line.len() || attempt.played.len() % 2 == 0 {
                return None;
            }
            PuzzleState::Waiting(attempt)
        }
        StoredState::Solved {
            puzzle,
            played,
            helped,
        } => PuzzleState::Solved(restore_attempt(puzzle, &played, HintStep::None, helped)?),
        StoredState::Failed {
            puzzle,
            played,
            hint,
            helped,
        } => PuzzleState::Failed(restore_attempt(puzzle, &played, hint, helped)?),
    };
    let excluded = Arc::new(stored.results.keys().cloned().collect());
    Some(PuzzleSession {
        state,
        filter: stored.filter,
        seed: stored.seed,
        cursor: stored.cursor,
        results: stored.results,
        excluded,
        progress: stored.progress,
        history: stored.history,
    })
}

fn restore_attempt(
    puzzle: Puzzle,
    played_texts: &[String],
    hint: HintStep,
    helped: bool,
) -> Option<Attempt> {
    let line = PuzzleLine::parse(&puzzle.fen, &puzzle.moves).ok()?;
    let setup = line.uci_at(0)?;
    let first = played_texts.first()?;
    if !first.eq_ignore_ascii_case(setup) {
        return None;
    }
    let mut position = line.start_position().clone();
    let mut played = Vec::with_capacity(played_texts.len());
    for text in played_texts {
        let mv = parse_move(&position, text)?;
        let uci = canonical_uci(mv);
        position = position.play(mv).ok()?;
        played.push(PlayedMove { uci });
    }
    Some(Attempt {
        puzzle,
        line,
        position,
        played,
        hint,
        helped,
        retrying: false,
    })
}
