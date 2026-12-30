//! Next-puzzle application and pure state changes of solving.

use std::sync::Arc;
use std::time::Duration;

use super::SolvePuzzles;
use super::calculate_range;
use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::Puzzle;
use super::describe_session::{HintStep, MoveResult};
use super::error::SolvePuzzlesError;
use super::request_next::{NextPuzzleOutcome, NextPuzzleRequest, NextPuzzleResult};
use super::{show_hint, submit_move};

struct PuzzleStart {
    puzzle: Puzzle,
    cursor: u64,
    filter: PuzzleFilter,
}

struct PuzzleEnd {
    reason: super::EndReason,
    cursor: u64,
    filter: PuzzleFilter,
}

impl SolvePuzzles {
    /// Takes a request for the next puzzle without doing I/O.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::NoDatabase`] when no database is open.
    pub fn request_next(&mut self) -> Result<NextPuzzleRequest, SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut filter = open.session.filter().clone();
        let mut cursor = open.session.cursor();
        let mut widen = false;
        if self.settings.progressive
            && let (Some(outcome), Some(puzzle)) =
                (open.session.state().outcome(), open.session.current())
            && let Some(range) = calculate_range::next_range(filter.range, puzzle.rating, outcome)
        {
            filter.range = range;
            cursor = 0;
            widen = true;
        }
        let handle = Arc::clone(&open.handle);
        let seed = open.session.seed();
        let exclude = open.session.excluded();
        let revision = self.touch();
        Ok(NextPuzzleRequest {
            revision,
            handle,
            seed,
            exclude,
            filter,
            cursor,
            widen,
        })
    }

    /// Applies a finished next-puzzle job when it belongs to the current state.
    ///
    /// # Errors
    ///
    /// Returns a typed database or puzzle data error from the job.
    pub fn apply_next_result(
        &mut self,
        result: NextPuzzleResult,
        now: Duration,
    ) -> Result<Option<&Puzzle>, SolvePuzzlesError> {
        if result.revision != self.revision {
            return Ok(None);
        }
        if self.open.is_none() {
            self.touch();
            return Err(SolvePuzzlesError::NoDatabase);
        }
        match result.outcome {
            Err(error) => {
                self.touch();
                Err(error)
            }
            Ok(NextPuzzleOutcome::Started {
                puzzle,
                cursor,
                filter,
            }) => self.apply_started(
                PuzzleStart {
                    puzzle,
                    cursor,
                    filter,
                },
                now,
            ),
            Ok(NextPuzzleOutcome::Ended {
                reason,
                cursor,
                filter,
            }) => {
                self.apply_ended(
                    &PuzzleEnd {
                        reason,
                        cursor,
                        filter,
                    },
                    now,
                );
                Ok(None)
            }
        }
    }

    fn apply_started(
        &mut self,
        start: PuzzleStart,
        now: Duration,
    ) -> Result<Option<&Puzzle>, SolvePuzzlesError> {
        let PuzzleStart {
            puzzle,
            cursor,
            filter,
        } = start;
        let line =
            match kingfisher_domain::solve_puzzles::PuzzleLine::parse(&puzzle.fen, &puzzle.moves) {
                Ok(line) => line,
                Err(_) => {
                    self.touch();
                    return Err(SolvePuzzlesError::InvalidPuzzle);
                }
            };
        let Some(open) = &mut self.open else {
            return Err(SolvePuzzlesError::NoDatabase);
        };
        let mut candidate = open.session.clone();
        candidate.filter = filter.clone();
        candidate.cursor = cursor;
        candidate.begin(puzzle, line, cursor)?;
        open.session = candidate;
        self.settings.range = filter.range;
        self.writer.changed(Some(now));
        self.touch();
        Ok(self.current())
    }

    fn apply_ended(&mut self, end: &PuzzleEnd, now: Duration) {
        let Some(open) = &mut self.open else {
            return;
        };
        let mut candidate = open.session.clone();
        candidate.filter = end.filter.clone();
        candidate.cursor = end.cursor;
        candidate.end(end.reason);
        open.session = candidate;
        self.settings.range = end.filter.range;
        self.writer.changed(Some(now));
        self.touch();
    }

    /// Submits one move; the state changes at once and a finished puzzle
    /// schedules the debounced session save.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no puzzle is waiting or the move is illegal.
    pub fn submit_move(
        &mut self,
        uci: &str,
        now: Duration,
    ) -> Result<MoveResult, SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        let result = submit_move::submit_move(&mut candidate, uci)?;
        let ends = matches!(
            result,
            MoveResult::Wrong | MoveResult::Correct { finished: true }
        );
        open.session = candidate;
        self.writer.changed(ends.then_some(now));
        self.touch();
        Ok(result)
    }

    /// Advances the hint one step; the solution step ends the puzzle and
    /// schedules the debounced session save.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no puzzle is waiting.
    pub fn hint(&mut self, now: Duration) -> Result<HintStep, SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        let step = show_hint::use_hint(&mut candidate)?;
        open.session = candidate;
        self.writer
            .changed((step == HintStep::Solution).then_some(now));
        self.touch();
        Ok(step)
    }

    /// Shows the full solution, failing the waiting or failed puzzle.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no attempt is open.
    pub fn reveal_solution(&mut self, now: Duration) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        show_hint::reveal_solution(&mut candidate)?;
        open.session = candidate;
        self.writer.changed(Some(now));
        self.touch();
        Ok(())
    }

    /// Restarts the current puzzle without changing recorded results.
    ///
    /// # Errors
    ///
    /// Returns a typed error when there is no puzzle.
    pub fn replay(&mut self) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        show_hint::replay(&mut candidate)?;
        open.session = candidate;
        self.writer.changed(None);
        self.touch();
        Ok(())
    }

    /// Starts the whole session over with a new seed and no recorded results.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::NoDatabase`] when no database is open.
    pub fn start_over(&mut self, seed: u64, now: Duration) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        candidate.start_over(seed);
        open.session = candidate;
        self.writer.changed(Some(now));
        self.touch();
        Ok(())
    }
}
