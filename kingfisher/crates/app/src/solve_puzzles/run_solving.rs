//! Next-puzzle application and pure state changes of solving.

use std::sync::Arc;
use std::time::Duration;

use super::SessionNotice;
use super::SolvePuzzles;
use super::calculate_range;
use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::Puzzle;
use super::describe_session::{HintStep, MoveResult, PuzzleState};
use super::error::SolvePuzzlesError;
use super::request_next::{
    NextPuzzleApplication, NextPuzzleOutcome, NextPuzzleRequest, NextPuzzleResult,
};
use super::{show_hint, submit_move};

struct PuzzleStart {
    puzzle: Puzzle,
    line: Box<kingfisher_domain::solve_puzzles::PuzzleLine>,
    cursor: u64,
    filter: PuzzleFilter,
    skipped: u64,
}

struct PuzzleEnd {
    reason: super::EndReason,
    cursor: u64,
    filter: PuzzleFilter,
    skipped: u64,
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
        let widen = self.settings.progressive;
        if widen
            && let (Some(outcome), Some(puzzle)) =
                (open.session.state().outcome(), open.session.current())
            && let Some(range) = calculate_range::next_range(filter.range, puzzle.rating, outcome)
        {
            filter.range = range;
            cursor = 0;
        }
        let handle = Arc::clone(&open.handle);
        let seed = open.session.seed();
        let exclude = open.session.excluded();
        self.next_job = self.next_job.wrapping_add(1);
        Ok(NextPuzzleRequest {
            job: self.next_job,
            database_epoch: self.database_epoch,
            filter_epoch: self.filter_epoch,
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
    ) -> Result<NextPuzzleApplication, SolvePuzzlesError> {
        if result.job != self.next_job || result.database_epoch != self.database_epoch {
            return Ok(NextPuzzleApplication::Stale);
        }
        if result.filter_epoch != self.filter_epoch {
            return Ok(NextPuzzleApplication::StaleFilterChanged);
        }
        if self.open.is_none() {
            return Err(SolvePuzzlesError::NoDatabase);
        }
        match result.outcome {
            Err(error) => Err(error),
            Ok(NextPuzzleOutcome::Started {
                puzzle,
                line,
                cursor,
                filter,
                skipped,
            }) => {
                self.apply_started(
                    PuzzleStart {
                        puzzle,
                        line,
                        cursor,
                        filter,
                        skipped,
                    },
                    now,
                )?;
                Ok(NextPuzzleApplication::Started)
            }
            Ok(NextPuzzleOutcome::Ended {
                reason,
                cursor,
                filter,
                skipped,
            }) => {
                self.apply_ended(
                    &PuzzleEnd {
                        reason,
                        cursor,
                        filter,
                        skipped,
                    },
                    now,
                );
                Ok(NextPuzzleApplication::Ended)
            }
        }
    }

    fn apply_started(
        &mut self,
        start: PuzzleStart,
        now: Duration,
    ) -> Result<(), SolvePuzzlesError> {
        let PuzzleStart {
            puzzle,
            line,
            cursor,
            filter,
            skipped,
        } = start;
        let Some(open) = &mut self.open else {
            return Err(SolvePuzzlesError::NoDatabase);
        };
        open.session.begin(puzzle, *line, cursor)?;
        open.session.filter = filter.clone();
        if skipped > 0 {
            open.notice = Some(SessionNotice::DamagedPuzzles { count: skipped });
        }
        self.settings.range = filter.range;
        self.writer.changed(Some(now));
        self.started_at = Some(now);
        self.elapsed_base = Duration::ZERO;
        self.last_elapsed_ms = 0;
        self.last_attempt = self
            .open
            .as_ref()
            .and_then(|open| open.session.state().attempt().cloned());
        Ok(())
    }

    fn apply_ended(&mut self, end: &PuzzleEnd, now: Duration) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.session.filter = end.filter.clone();
        open.session.cursor = end.cursor;
        open.session.end(end.reason);
        if end.skipped > 0 {
            open.notice = Some(SessionNotice::DamagedPuzzles { count: end.skipped });
        }
        self.settings.range = end.filter.range;
        self.writer.changed(Some(now));
        self.started_at = None;
        self.elapsed_base = Duration::ZERO;
        self.opponent_moving = false;
        self.opponent_move_at = None;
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
        let elapsed = self.elapsed_at(now);
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let result = submit_move::submit_move(&mut open.session, uci, elapsed)?;
        let ends = matches!(
            result,
            MoveResult::Wrong | MoveResult::Correct { finished: true }
        );
        self.writer.changed(ends.then_some(now));
        if ends {
            self.last_elapsed_ms = super::describe_tab::duration_ms(elapsed);
            self.started_at = None;
            self.elapsed_base = Duration::ZERO;
        }
        self.last_attempt = open.session.state().attempt().cloned();
        Ok(result)
    }

    /// Advances the hint one step; the solution step ends the puzzle and
    /// schedules the debounced session save.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no puzzle is waiting.
    pub fn hint(&mut self, now: Duration) -> Result<HintStep, SolvePuzzlesError> {
        let elapsed = self.elapsed_at(now);
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        let step = show_hint::use_hint(&mut open.session, elapsed)?;
        self.writer
            .changed((step == HintStep::Solution).then_some(now));
        if step == HintStep::Solution {
            self.last_elapsed_ms = super::describe_tab::duration_ms(elapsed);
            self.started_at = None;
            self.elapsed_base = Duration::ZERO;
        }
        self.last_attempt = open.session.state().attempt().cloned();
        Ok(step)
    }

    /// Shows the full solution, failing the waiting or failed puzzle.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no attempt is open.
    pub fn reveal_solution(&mut self, now: Duration) -> Result<(), SolvePuzzlesError> {
        let elapsed = self.elapsed_at(now);
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        show_hint::reveal_solution(&mut open.session, elapsed)?;
        self.writer.changed(Some(now));
        self.last_elapsed_ms = super::describe_tab::duration_ms(elapsed);
        self.started_at = None;
        self.elapsed_base = Duration::ZERO;
        self.last_attempt = open.session.state().attempt().cloned();
        Ok(())
    }

    /// Restarts the current puzzle without changing recorded results.
    ///
    /// # Errors
    ///
    /// Returns a typed error when there is no puzzle.
    pub fn replay(&mut self) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        show_hint::replay(&mut open.session)?;
        self.writer.changed(None);
        self.started_at = None;
        self.elapsed_base = Duration::ZERO;
        self.last_elapsed_ms = 0;
        self.last_attempt = open.session.state().attempt().cloned();
        Ok(())
    }

    pub(super) fn elapsed_at(&self, now: Duration) -> Duration {
        let running = self
            .started_at
            .map(|started| now.saturating_sub(started))
            .unwrap_or_default();
        self.elapsed_base.saturating_add(running)
    }

    /// Stops counting solving time until [`Self::resume_clock`].
    pub(super) fn pause_clock(&mut self, now: Duration) {
        if self.is_waiting()
            && let Some(started) = self.started_at.take()
        {
            self.elapsed_base = self
                .elapsed_base
                .saturating_add(now.saturating_sub(started));
        }
    }

    pub(super) fn resume_clock(&mut self, now: Duration) {
        if self.is_waiting() && self.started_at.is_none() {
            self.started_at = Some(now);
        }
    }

    fn is_waiting(&self) -> bool {
        matches!(
            self.open.as_ref().map(|open| open.session.state()),
            Some(PuzzleState::Waiting(_))
        )
    }

    /// Starts the whole session over with a new seed and no recorded results.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::NoDatabase`] when no database is open.
    pub fn start_over(&mut self, seed: u64, now: Duration) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        open.session.start_over(seed);
        self.writer.changed(Some(now));
        self.last_attempt = None;
        self.started_at = None;
        self.elapsed_base = Duration::ZERO;
        self.last_elapsed_ms = 0;
        self.solution_cursor = None;
        self.tab_error = None;
        self.opponent_moving = false;
        self.opponent_move_at = None;
        self.wrong_move_at = None;
        Ok(())
    }
}
