//! One blocking next-puzzle job: skip answered puzzles and widen if needed.

use std::collections::BTreeSet;
use std::sync::Arc;

use kingfisher_domain::solve_puzzles::PuzzleLine;

use crate::run_jobs::Cancel;

use super::calculate_range;
use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::{Puzzle, PuzzleId};
use super::describe_session::EndReason;
use super::error::SolvePuzzlesError;
use super::port::{NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, PuzzleDatabaseHandle};

/// A request to fetch the next puzzle from the open handle.
pub struct NextPuzzleRequest {
    pub(super) job: u64,
    pub(super) database_epoch: u64,
    pub(super) filter_epoch: u64,
    pub(super) handle: Arc<dyn PuzzleDatabaseHandle>,
    pub(super) seed: u64,
    pub(super) exclude: Arc<BTreeSet<PuzzleId>>,
    pub(super) filter: PuzzleFilter,
    pub(super) cursor: u64,
    pub(super) widen: bool,
}

/// Result of one next-puzzle job.
pub struct NextPuzzleResult {
    pub(super) job: u64,
    pub(super) database_epoch: u64,
    pub(super) filter_epoch: u64,
    pub(super) outcome: Result<NextPuzzleOutcome, SolvePuzzlesError>,
}

/// What happened when one next-puzzle result was offered to the flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextPuzzleApplication {
    /// A puzzle was applied and is now current.
    Started,
    /// The session ended because the order or match list is used up.
    Ended,
    /// A newer next job started or the open database changed.
    Stale,
    /// The filter changed while the job ran; request the next puzzle again.
    StaleFilterChanged,
}

impl NextPuzzleApplication {
    /// Whether the caller should immediately request the next puzzle again.
    pub const fn needs_new_request(self) -> bool {
        matches!(self, Self::StaleFilterChanged)
    }
}

pub(super) enum NextPuzzleOutcome {
    Started {
        puzzle: Puzzle,
        line: Box<PuzzleLine>,
        cursor: u64,
        filter: PuzzleFilter,
        skipped: u64,
    },
    Ended {
        reason: EndReason,
        cursor: u64,
        filter: PuzzleFilter,
        skipped: u64,
    },
}

impl NextPuzzleRequest {
    /// Runs the blocking lookup on the handle, skipping answered puzzles.
    pub fn run(self, cancel: &Cancel) -> NextPuzzleResult {
        let outcome = self.run_inner(cancel);
        NextPuzzleResult {
            job: self.job,
            database_epoch: self.database_epoch,
            filter_epoch: self.filter_epoch,
            outcome,
        }
    }

    fn run_inner(&self, cancel: &Cancel) -> Result<NextPuzzleOutcome, SolvePuzzlesError> {
        let mut state = StepState {
            filter: self.filter.clone(),
            cursor: self.cursor,
            skipped: 0,
        };
        loop {
            match self.step(&mut state, cancel)? {
                Step::Continue => {}
                Step::Done(outcome) => return Ok(*outcome),
            }
        }
    }

    fn step(&self, state: &mut StepState, cancel: &Cancel) -> Result<Step, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let query = NextPuzzleQuery {
            filter: &state.filter,
            seed: self.seed,
            cursor: state.cursor,
            exclude: &self.exclude,
        };
        match self.handle.next_puzzle(query, cancel)? {
            NextPuzzleAnswer::Puzzle(next) => Ok(self.accept(next, state)),
            NextPuzzleAnswer::Exhausted { match_count } => Ok(self.exhausted(match_count, state)),
        }
    }

    fn accept(&self, next: NextPuzzle, state: &mut StepState) -> Step {
        state.cursor = next.next_cursor;
        if self.exclude.contains(&next.puzzle.id) {
            return Step::Continue;
        }
        let Ok(line) = PuzzleLine::parse(&next.puzzle.fen, &next.puzzle.moves) else {
            state.skipped = state.skipped.saturating_add(1);
            return Step::Continue;
        };
        Step::Done(Box::new(NextPuzzleOutcome::Started {
            puzzle: next.puzzle,
            line: Box::new(line),
            cursor: state.cursor,
            filter: state.filter.clone(),
            skipped: state.skipped,
        }))
    }

    fn exhausted(&self, match_count: u64, state: &mut StepState) -> Step {
        if let Some(range) = self.widened(state.filter.range) {
            state.filter.range = range;
            state.cursor = 0;
            return Step::Continue;
        }
        Step::Done(Box::new(ended(
            match_count,
            state.cursor,
            state.filter.clone(),
            state.skipped,
        )))
    }

    fn widened(&self, range: super::RatingRange) -> Option<super::RatingRange> {
        if self.widen {
            calculate_range::widen(range)
        } else {
            None
        }
    }
}

struct StepState {
    filter: PuzzleFilter,
    cursor: u64,
    skipped: u64,
}

enum Step {
    Continue,
    Done(Box<NextPuzzleOutcome>),
}

fn ended(match_count: u64, cursor: u64, filter: PuzzleFilter, skipped: u64) -> NextPuzzleOutcome {
    let reason = if match_count == 0 {
        EndReason::NoMatchingPuzzles
    } else {
        EndReason::AllShown
    };
    NextPuzzleOutcome::Ended {
        reason,
        cursor,
        filter,
        skipped,
    }
}
