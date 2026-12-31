//! The state of one puzzle session and its plain values.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use kingfisher_domain::solve_puzzles::PuzzleLine;
use serde::{Deserialize, Serialize};
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move};

use super::describe_filter::PuzzleFilter;
use super::describe_progress::{HISTORY_LIMIT, PuzzleProgress, PuzzleResultRecord};
use super::describe_puzzle::{Puzzle, PuzzleId};
use super::error::SolvePuzzlesError;

/// The result recorded for one puzzle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PuzzleOutcome {
    /// Solved without help.
    Solved,
    /// Solved after a hint was shown; hints include the solution step.
    SolvedWithHelp,
    /// A wrong move or the shown solution failed the puzzle.
    Failed,
}

/// How much of the hint sequence is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HintStep {
    /// No hint shown.
    None,
    /// The piece that moves is marked.
    Piece,
    /// The target square is marked.
    Target,
    /// The full solution is shown.
    Solution,
}

/// Why a session has no current puzzle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// No puzzle was requested yet.
    NotStarted,
    /// The filter changed, discarding the previous puzzle.
    FilterChanged,
    /// No puzzle matches the filter.
    NoMatchingPuzzles,
    /// Every matching puzzle has been shown.
    AllShown,
}

/// One played move in UCI notation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayedMove {
    /// Canonical UCI text, such as `e1g1` or `e7e8q`.
    pub uci: String,
}

/// The current attempt at one puzzle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub(super) puzzle: Puzzle,
    pub(super) line: PuzzleLine,
    pub(super) position: Chess,
    pub(super) played: Vec<PlayedMove>,
    pub(super) hint: HintStep,
    pub(super) helped: bool,
}

impl Attempt {
    /// The puzzle being attempted.
    pub fn puzzle(&self) -> &Puzzle {
        &self.puzzle
    }

    /// The full solution line.
    pub fn line(&self) -> &PuzzleLine {
        &self.line
    }

    /// The current position.
    pub fn position(&self) -> &Chess {
        &self.position
    }

    /// Moves already played, including automatic opponent moves.
    pub fn played(&self) -> &[PlayedMove] {
        &self.played
    }

    /// Which hint step is shown.
    pub fn hint(&self) -> HintStep {
        self.hint
    }

    /// Whether any hint was shown during this attempt.
    pub fn was_helped(&self) -> bool {
        self.helped
    }
}

/// The state machine of one puzzle session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PuzzleState {
    /// Waiting for the player's move.
    Waiting(Attempt),
    /// The current puzzle was solved.
    Solved(Attempt),
    /// The current puzzle failed.
    Failed(Attempt),
    /// No puzzle is active.
    Ended(EndReason),
}

impl PuzzleState {
    /// The active or finished attempt, if any.
    pub fn attempt(&self) -> Option<&Attempt> {
        match self {
            Self::Waiting(attempt) | Self::Solved(attempt) | Self::Failed(attempt) => Some(attempt),
            Self::Ended(_) => None,
        }
    }

    /// The result of the finished current puzzle, if any.
    pub fn outcome(&self) -> Option<PuzzleOutcome> {
        match self {
            Self::Solved(attempt) => Some(solved_outcome(attempt)),
            Self::Failed(_) => Some(PuzzleOutcome::Failed),
            Self::Waiting(_) | Self::Ended(_) => None,
        }
    }
}

/// Result of submitting a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveResult {
    /// The move solved the step or the whole puzzle.
    Correct {
        /// Whether the puzzle is now solved.
        finished: bool,
    },
    /// The move was legal but wrong.
    Wrong,
}

/// The runtime state of one puzzle session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleSession {
    pub(super) state: PuzzleState,
    pub(super) filter: PuzzleFilter,
    pub(super) seed: u64,
    pub(super) cursor: u64,
    pub(super) results: BTreeMap<PuzzleId, PuzzleOutcome>,
    pub(super) excluded: Arc<BTreeSet<PuzzleId>>,
    pub(super) progress: PuzzleProgress,
    pub(super) history: Vec<PuzzleResultRecord>,
}

impl PuzzleSession {
    /// Creates a session that has not fetched a puzzle yet.
    pub fn new(filter: PuzzleFilter, seed: u64) -> Self {
        Self {
            state: PuzzleState::Ended(EndReason::NotStarted),
            filter,
            seed,
            cursor: 0,
            results: BTreeMap::new(),
            excluded: Arc::new(BTreeSet::new()),
            progress: PuzzleProgress::default(),
            history: Vec::new(),
        }
    }

    /// Creates a session with already recorded results and no active puzzle.
    pub fn with_results(
        filter: PuzzleFilter,
        seed: u64,
        results: BTreeMap<PuzzleId, PuzzleOutcome>,
    ) -> Self {
        let excluded = Arc::new(results.keys().cloned().collect());
        Self {
            state: PuzzleState::Ended(EndReason::NotStarted),
            filter,
            seed,
            cursor: 0,
            results,
            excluded,
            progress: PuzzleProgress::default(),
            history: Vec::new(),
        }
    }

    /// The current puzzle state.
    pub fn state(&self) -> &PuzzleState {
        &self.state
    }

    /// The active filter.
    pub fn filter(&self) -> &PuzzleFilter {
        &self.filter
    }

    /// The seed of the session's random order.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The permutation cursor for the next request.
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// The recorded result of a puzzle, never changed once set.
    pub fn outcome_for(&self, puzzle_id: &PuzzleId) -> Option<PuzzleOutcome> {
        self.results.get(puzzle_id).copied()
    }

    /// Every recorded result.
    pub fn results(&self) -> &BTreeMap<PuzzleId, PuzzleOutcome> {
        &self.results
    }

    /// Identifiers with a recorded result, shared with next requests.
    pub fn excluded(&self) -> Arc<BTreeSet<PuzzleId>> {
        Arc::clone(&self.excluded)
    }

    /// The current or last puzzle, if any.
    pub fn current(&self) -> Option<&Puzzle> {
        self.state.attempt().map(Attempt::puzzle)
    }

    /// Changes the filter, discarding the current puzzle and its order while
    /// keeping every recorded result.
    pub fn apply_filter(&mut self, filter: PuzzleFilter) {
        self.filter = filter;
        self.cursor = 0;
        self.state = PuzzleState::Ended(EndReason::FilterChanged);
    }

    pub(super) fn record_result(
        &mut self,
        puzzle: Puzzle,
        outcome: PuzzleOutcome,
        elapsed: Duration,
    ) -> bool {
        let puzzle_id = puzzle.id.clone();
        let Entry::Vacant(entry) = self.results.entry(puzzle_id.clone()) else {
            return false;
        };
        entry.insert(outcome);
        Arc::make_mut(&mut self.excluded).insert(puzzle_id);
        self.note_result(puzzle, outcome, elapsed);
        true
    }

    /// Aggregate numbers of this session.
    pub fn progress(&self) -> PuzzleProgress {
        self.progress
    }

    /// The most recent results, newest first.
    pub fn history(&self) -> &[PuzzleResultRecord] {
        &self.history
    }

    fn note_result(&mut self, puzzle: Puzzle, outcome: PuzzleOutcome, elapsed: Duration) {
        self.progress.record(outcome, elapsed);
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.history.insert(
            0,
            PuzzleResultRecord {
                puzzle,
                outcome,
                elapsed_ms: millis,
            },
        );
        self.history.truncate(HISTORY_LIMIT);
    }

    /// Clears every recorded result and starts a fresh order with `seed`.
    pub fn start_over(&mut self, seed: u64) {
        self.results.clear();
        self.excluded = Arc::new(BTreeSet::new());
        self.progress = PuzzleProgress::default();
        self.history.clear();
        self.seed = seed;
        self.cursor = 0;
        self.state = PuzzleState::Ended(EndReason::NotStarted);
    }

    pub(super) fn begin(
        &mut self,
        puzzle: Puzzle,
        line: PuzzleLine,
        next_cursor: u64,
    ) -> Result<(), SolvePuzzlesError> {
        let attempt = attempt_from_start(puzzle, line).ok_or(SolvePuzzlesError::InvalidPuzzle)?;
        self.cursor = next_cursor;
        self.state = PuzzleState::Waiting(attempt);
        Ok(())
    }

    pub(super) fn end(&mut self, reason: EndReason) {
        self.state = PuzzleState::Ended(reason);
    }

    pub(super) fn revisit(
        &mut self,
        puzzle: Puzzle,
        line: PuzzleLine,
    ) -> Result<(), SolvePuzzlesError> {
        let attempt = attempt_from_start(puzzle, line).ok_or(SolvePuzzlesError::InvalidPuzzle)?;
        self.state = PuzzleState::Waiting(attempt);
        Ok(())
    }

    pub(super) fn take_back_wrong_move(&mut self) -> Result<(), SolvePuzzlesError> {
        let PuzzleState::Failed(attempt) = &self.state else {
            return Ok(());
        };
        let mut restored = attempt.clone();
        if restored.played.pop().is_none() {
            return Err(SolvePuzzlesError::InvalidPuzzle);
        }
        let position = restored
            .line
            .position_after(restored.played.len())
            .cloned()
            .ok_or(SolvePuzzlesError::InvalidPuzzle)?;
        restored.position = position;
        restored.hint = HintStep::None;
        self.state = PuzzleState::Waiting(restored);
        Ok(())
    }
}

pub(super) fn attempt_from_start(puzzle: Puzzle, line: PuzzleLine) -> Option<Attempt> {
    let setup = line.uci_at(0)?.to_owned();
    let position = line.position_after(1)?.clone();
    Some(Attempt {
        puzzle,
        line,
        position,
        played: vec![PlayedMove { uci: setup }],
        hint: HintStep::None,
        helped: false,
    })
}

pub(super) fn solved_outcome(attempt: &Attempt) -> PuzzleOutcome {
    if attempt.helped {
        PuzzleOutcome::SolvedWithHelp
    } else {
        PuzzleOutcome::Solved
    }
}

pub(super) fn canonical_uci(mv: Move) -> String {
    UciMove::from_move(mv, CastlingMode::Standard).to_string()
}
