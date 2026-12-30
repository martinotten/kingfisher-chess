//! One blocking next-puzzle job: skip answered puzzles and widen if needed.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::run_jobs::Cancel;

use super::calculate_range;
use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::{Puzzle, PuzzleId};
use super::describe_session::EndReason;
use super::error::SolvePuzzlesError;
use super::port::{NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, PuzzleDatabaseHandle};

/// A request to fetch the next puzzle from the open handle.
pub struct NextPuzzleRequest {
    pub(super) revision: u64,
    pub(super) handle: Arc<dyn PuzzleDatabaseHandle>,
    pub(super) seed: u64,
    pub(super) exclude: Arc<BTreeSet<PuzzleId>>,
    pub(super) filter: PuzzleFilter,
    pub(super) cursor: u64,
    pub(super) widen: bool,
}

/// Result of one next-puzzle job.
pub struct NextPuzzleResult {
    pub(super) revision: u64,
    pub(super) outcome: Result<NextPuzzleOutcome, SolvePuzzlesError>,
}

pub(super) enum NextPuzzleOutcome {
    Started {
        puzzle: Puzzle,
        cursor: u64,
        filter: PuzzleFilter,
    },
    Ended {
        reason: EndReason,
        cursor: u64,
        filter: PuzzleFilter,
    },
}

impl NextPuzzleRequest {
    /// Runs the blocking lookup on the handle, skipping answered puzzles.
    pub fn run(self, cancel: &Cancel) -> NextPuzzleResult {
        let outcome = self.run_inner(cancel);
        NextPuzzleResult {
            revision: self.revision,
            outcome,
        }
    }

    fn run_inner(&self, cancel: &Cancel) -> Result<NextPuzzleOutcome, SolvePuzzlesError> {
        let mut filter = self.filter.clone();
        let mut cursor = self.cursor;
        loop {
            match self.step(&mut filter, &mut cursor, cancel)? {
                Step::Continue => {}
                Step::Done(outcome) => return Ok(outcome),
            }
        }
    }

    fn step(
        &self,
        filter: &mut PuzzleFilter,
        cursor: &mut u64,
        cancel: &Cancel,
    ) -> Result<Step, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let query = NextPuzzleQuery {
            filter,
            seed: self.seed,
            cursor: *cursor,
        };
        match self.handle.next_puzzle(query, cancel)? {
            NextPuzzleAnswer::Puzzle(next) => Ok(self.accept(next, filter, cursor)),
            NextPuzzleAnswer::Exhausted { match_count } => {
                Ok(self.exhausted(match_count, filter, cursor))
            }
        }
    }

    fn accept(&self, next: NextPuzzle, filter: &PuzzleFilter, cursor: &mut u64) -> Step {
        *cursor = next.next_cursor;
        if self.exclude.contains(&next.puzzle.id) {
            return Step::Continue;
        }
        Step::Done(NextPuzzleOutcome::Started {
            puzzle: next.puzzle,
            cursor: *cursor,
            filter: filter.clone(),
        })
    }

    fn exhausted(&self, match_count: u64, filter: &mut PuzzleFilter, cursor: &mut u64) -> Step {
        if let Some(range) = self.widened(filter.range) {
            filter.range = range;
            *cursor = 0;
            return Step::Continue;
        }
        Step::Done(ended(match_count, *cursor, filter.clone()))
    }

    fn widened(&self, range: super::RatingRange) -> Option<super::RatingRange> {
        if self.widen {
            calculate_range::widen(range)
        } else {
            None
        }
    }
}

enum Step {
    Continue,
    Done(NextPuzzleOutcome),
}

fn ended(match_count: u64, cursor: u64, filter: PuzzleFilter) -> NextPuzzleOutcome {
    let reason = if match_count == 0 {
        EndReason::NoMatchingPuzzles
    } else {
        EndReason::AllShown
    };
    NextPuzzleOutcome::Ended {
        reason,
        cursor,
        filter,
    }
}
