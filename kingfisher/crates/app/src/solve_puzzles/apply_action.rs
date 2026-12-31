//! The tab action/effect boundary of the puzzle flow.

use std::time::Duration;

use super::describe_session::{EndReason, HintStep, MoveResult, PuzzleState};
use super::error::SolvePuzzlesError;
use super::{PuzzleAction, PuzzleEffect, SolvePuzzles};

/// Time before a wrong move is taken back to the puzzle's start position.
pub(super) const WRONG_MOVE_MS: Duration = Duration::from_millis(650);

impl SolvePuzzles {
    /// Applies one action and returns the background jobs the owner must run.
    pub fn apply(&mut self, action: PuzzleAction, now: Duration) -> Vec<PuzzleEffect> {
        self.last_now = now;
        match action {
            PuzzleAction::OpenDatabase(path) => self.apply_open_database(&path),
            PuzzleAction::OpenResult(result) => self.apply_open_result_action(*result, now),
            PuzzleAction::FinishOpponentMove => self.apply_finish_opponent(now),
            PuzzleAction::Next => self.start_next_effect(),
            PuzzleAction::NextResult(result) => self.apply_next_result_action(*result, now),
            PuzzleAction::SubmitMove(text) => self.apply_submit_move(text, now),
            PuzzleAction::Hint => self.apply_hint(now),
            PuzzleAction::RevealSolution => self.apply_reveal(now),
            PuzzleAction::Replay => self.apply_replay(now),
            PuzzleAction::ReplayBack => self.apply_replay_step(-1),
            PuzzleAction::ReplayForward => self.apply_replay_step(1),
            PuzzleAction::ReplayStart => self.apply_replay_jump(false),
            PuzzleAction::ReplayEnd => self.apply_replay_jump(true),
            PuzzleAction::StartOver => self.apply_start_over(now),
            PuzzleAction::OpenHistory(index) => self.apply_open_history(index, now),
            PuzzleAction::SetFilter(filter) => self.apply_set_filter(filter, now),
            PuzzleAction::SetSettings(settings) => self.apply_set_settings(settings, now),
            PuzzleAction::Analyse => self.apply_analyse(),
            PuzzleAction::DeleteDatabase => self.apply_delete(),
            PuzzleAction::DeleteResult(result) => self.apply_delete_result_action(result),
            PuzzleAction::SaveNow | PuzzleAction::RetrySave => self.apply_save_now(now),
            PuzzleAction::Timer => self.apply_timer(now),
            PuzzleAction::Close => self.apply_close(now),
            PuzzleAction::WriteResult(result) => self.apply_write_result(result, now),
            PuzzleAction::DismissError => {
                self.tab_error = None;
                Vec::new()
            }
            PuzzleAction::DismissNotice => {
                let _ = self.take_notice();
                Vec::new()
            }
            PuzzleAction::DismissSaveError => {
                self.save_error = None;
                self.save_retry_at = None;
                Vec::new()
            }
            PuzzleAction::SettingsSaveResult(result) => self.apply_settings_save_result(result),
            PuzzleAction::Pause => {
                self.pause_clock(now);
                Vec::new()
            }
            PuzzleAction::Resume => {
                self.resume_clock(now);
                Vec::new()
            }
        }
    }

    fn pause_clock(&mut self, now: Duration) {
        let waiting = matches!(
            self.open.as_ref().map(|open| open.session.state()),
            Some(PuzzleState::Waiting(_))
        );
        if !waiting {
            return;
        }
        if let Some(started) = self.started_at.take() {
            self.elapsed_base = self
                .elapsed_base
                .saturating_add(now.saturating_sub(started));
        }
    }

    fn resume_clock(&mut self, now: Duration) {
        let waiting = matches!(
            self.open.as_ref().map(|open| open.session.state()),
            Some(PuzzleState::Waiting(_))
        );
        if waiting && self.started_at.is_none() {
            self.started_at = Some(now);
        }
    }

    fn apply_open_database(&mut self, path: &std::path::Path) -> Vec<PuzzleEffect> {
        let seed = self.next_seed;
        self.next_seed = self.next_seed.wrapping_add(1);
        let request = self.request_open(path, seed);
        self.loading_open = true;
        self.tab_error = None;
        vec![PuzzleEffect::Open(request)]
    }

    fn apply_open_result_action(
        &mut self,
        result: super::OpenPuzzleResult,
        now: Duration,
    ) -> Vec<PuzzleEffect> {
        let current = result.job == self.open_job;
        let database = result.database.clone();
        let outcome = self.apply_open_result(result);
        if current {
            self.loading_open = false;
        }
        match outcome {
            Ok(()) if current => {
                let mut effects = self.remember_open_database(database);
                effects.extend(self.after_open_success(now));
                effects
            }
            Ok(()) => Vec::new(),
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    fn remember_open_database(&mut self, database: std::path::PathBuf) -> Vec<PuzzleEffect> {
        if self.settings.last_database.as_ref() == Some(&database) {
            return Vec::new();
        }
        self.settings.last_database = Some(database);
        self.queue_settings_save()
    }

    fn after_open_success(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        self.tab_error = None;
        self.solution_cursor = None;
        self.opponent_moving = false;
        self.queued_move = None;
        self.wrong_move_at = None;
        self.opponent_move_at = None;
        self.elapsed_base = Duration::ZERO;
        self.last_elapsed_ms = 0;
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let waiting = matches!(open.session.state(), PuzzleState::Waiting(_));
        self.started_at = waiting.then_some(now);
        self.last_attempt = open.session.state().attempt().cloned();
        self.settings.range = open.session.filter().range;
        self.settings.themes = open.session.filter().themes.clone();
        if let Some(record) = open.session.history().iter().find(|record| {
            open.session
                .current()
                .is_some_and(|puzzle| puzzle.id == record.puzzle.id)
        }) {
            self.last_elapsed_ms = record.elapsed_ms;
        }
        let needs_next = matches!(
            open.session.state(),
            PuzzleState::Ended(EndReason::NotStarted | EndReason::FilterChanged)
        );
        if needs_next {
            self.start_next_effect()
        } else {
            Vec::new()
        }
    }

    pub(super) fn start_next_effect(&mut self) -> Vec<PuzzleEffect> {
        if self.loading_next {
            return Vec::new();
        }
        match self.request_next() {
            Ok(request) => {
                self.loading_next = true;
                self.tab_error = None;
                vec![PuzzleEffect::Next(request)]
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    fn apply_next_result_action(
        &mut self,
        result: super::NextPuzzleResult,
        now: Duration,
    ) -> Vec<PuzzleEffect> {
        let current = result.job == self.next_job;
        let applied = self.apply_next_result(result, now);
        if current {
            self.loading_next = false;
        }
        match applied {
            Ok(super::NextPuzzleApplication::Started) => {
                self.tab_error = None;
                self.solution_cursor = None;
                self.opponent_moving = true;
                self.opponent_move_at = Some(now);
                self.queued_move = None;
                self.wrong_move_at = None;
                self.elapsed_base = Duration::ZERO;
                self.started_at = Some(now);
                self.last_elapsed_ms = 0;
                Vec::new()
            }
            Ok(super::NextPuzzleApplication::Ended) => {
                self.tab_error = None;
                self.solution_cursor = None;
                self.opponent_moving = false;
                self.opponent_move_at = None;
                self.queued_move = None;
                self.wrong_move_at = None;
                self.started_at = None;
                self.elapsed_base = Duration::ZERO;
                self.last_attempt = None;
                Vec::new()
            }
            Ok(super::NextPuzzleApplication::StaleFilterChanged) => self.start_next_effect(),
            Ok(super::NextPuzzleApplication::Stale) => Vec::new(),
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    pub(super) fn apply_finish_opponent(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        if !self.opponent_moving {
            return Vec::new();
        }
        self.opponent_moving = false;
        self.opponent_move_at = None;
        if let Some(text) = self.queued_move.take() {
            return self.apply_submit_move(text, now);
        }
        Vec::new()
    }

    fn apply_submit_move(&mut self, text: String, now: Duration) -> Vec<PuzzleEffect> {
        if self.opponent_moving {
            if self.queued_move.is_none() {
                self.queued_move = Some(text);
            }
            return Vec::new();
        }
        match self.submit_move(&text, now) {
            Ok(result) => {
                self.tab_error = None;
                self.solution_cursor = None;
                if result == MoveResult::Wrong {
                    self.wrong_move_at = Some(now);
                    Vec::new()
                } else if self.settings.auto_next
                    && result == (MoveResult::Correct { finished: true })
                {
                    self.start_next_effect()
                } else {
                    Vec::new()
                }
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    fn apply_hint(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        match self.hint(now) {
            Ok(_) => {
                self.tab_error = None;
                self.solution_cursor = None;
                if let Some(open) = &self.open
                    && matches!(open.session.state(), PuzzleState::Failed(_))
                {
                    self.wrong_move_at = None;
                }
                Vec::new()
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    fn apply_reveal(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        match self.reveal_solution(now) {
            Ok(()) => {
                self.tab_error = None;
                self.solution_cursor = None;
                self.wrong_move_at = None;
                Vec::new()
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    fn apply_replay(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        match self.replay() {
            Ok(()) => {
                self.tab_error = None;
                self.solution_cursor = None;
                self.opponent_moving = true;
                self.opponent_move_at = Some(now);
                self.queued_move = None;
                self.wrong_move_at = None;
                self.elapsed_base = Duration::ZERO;
                self.started_at = Some(now);
                self.last_elapsed_ms = 0;
                Vec::new()
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    pub(super) fn solution_len(&self) -> Option<usize> {
        let attempt = self.open.as_ref()?.session.state().attempt()?;
        let state = self.open.as_ref()?.session.state();
        let allowed = matches!(state, PuzzleState::Solved(_))
            || matches!(state, PuzzleState::Failed(_) if attempt.hint() == HintStep::Solution);
        allowed.then_some(attempt.line().len())
    }

    fn apply_replay_step(&mut self, delta: isize) -> Vec<PuzzleEffect> {
        let Some(len) = self.solution_len() else {
            return Vec::new();
        };
        let current = self.solution_cursor.unwrap_or(len) as isize;
        let next = (current + delta).clamp(0, len as isize) as usize;
        self.solution_cursor = Some(next);
        Vec::new()
    }

    fn apply_replay_jump(&mut self, end: bool) -> Vec<PuzzleEffect> {
        let Some(len) = self.solution_len() else {
            return Vec::new();
        };
        self.solution_cursor = Some(if end { len } else { 0 });
        Vec::new()
    }

    fn apply_start_over(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        let seed = self.next_seed;
        self.next_seed = self.next_seed.wrapping_add(1);
        match self.start_over(seed, now) {
            Ok(()) => {
                self.opponent_moving = false;
                self.opponent_move_at = None;
                self.wrong_move_at = None;
                self.elapsed_base = Duration::ZERO;
                self.started_at = None;
                self.start_next_effect()
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    fn apply_open_history(&mut self, index: usize, now: Duration) -> Vec<PuzzleEffect> {
        let Some(open) = &self.open else {
            self.tab_error = Some(SolvePuzzlesError::NoDatabase);
            return Vec::new();
        };
        let Some(record) = open.session.history().get(index).cloned() else {
            return Vec::new();
        };
        let line = match kingfisher_domain::solve_puzzles::PuzzleLine::parse(
            &record.puzzle.fen,
            &record.puzzle.moves,
        ) {
            Ok(line) => line,
            Err(_) => {
                self.tab_error = Some(SolvePuzzlesError::InvalidPuzzle);
                return Vec::new();
            }
        };
        let Some(open) = &mut self.open else {
            return Vec::new();
        };
        if let Err(error) = open.session.revisit(record.puzzle, line) {
            self.tab_error = Some(error);
            return Vec::new();
        }
        self.last_attempt = open.session.state().attempt().cloned();
        self.tab_error = None;
        self.solution_cursor = None;
        self.opponent_moving = false;
        self.opponent_move_at = None;
        self.queued_move = None;
        self.wrong_move_at = None;
        self.elapsed_base = Duration::ZERO;
        self.started_at = Some(now);
        self.last_elapsed_ms = 0;
        self.writer.changed(Some(now));
        Vec::new()
    }
}
