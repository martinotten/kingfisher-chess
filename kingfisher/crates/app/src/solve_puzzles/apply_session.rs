//! Tab actions for filter, analysis, save retries, closing and deadlines.

use std::time::Duration;

use crate::remember_choice::Next;

use super::apply_action::WRONG_MOVE_MS;
use super::describe_filter::PuzzleFilter;
use super::error::SolvePuzzlesError;
use super::store_settings::PuzzleSettings;
use super::write_puzzle_pgn::build_puzzle_pgn;
use super::write_settings::{SettingsSaveRequest, SettingsSaveResult};
use super::{OPPONENT_MOVE_MS, PuzzleEffect, SolvePuzzles};

const SAVE_RETRY_MS: Duration = Duration::from_millis(300);

impl SolvePuzzles {
    pub(super) fn apply_set_filter(
        &mut self,
        filter: PuzzleFilter,
        now: Duration,
    ) -> Vec<PuzzleEffect> {
        let changed = filter != self.settings.filter();
        if let Err(error) = self.apply_filter(filter, now) {
            self.tab_error = Some(error);
            return Vec::new();
        }
        let mut effects = self.queue_settings_save();
        self.tab_error = None;
        if changed && self.open.is_some() {
            effects.extend(self.start_next_effect());
        }
        effects
    }

    pub(super) fn apply_set_settings(
        &mut self,
        settings: PuzzleSettings,
        now: Duration,
    ) -> Vec<PuzzleEffect> {
        let old_filter = self.settings.filter();
        let new_filter = settings.filter();
        if let Err(error) = self.set_settings(settings, now) {
            self.tab_error = Some(error);
            return Vec::new();
        }
        let mut effects = self.queue_settings_save();
        self.tab_error = None;
        if old_filter != new_filter && self.open.is_some() {
            effects.extend(self.start_next_effect());
        }
        effects
    }

    pub(super) fn queue_settings_save(&mut self) -> Vec<PuzzleEffect> {
        let Some(store) = self.store.clone() else {
            return Vec::new();
        };
        let Some(write) = self.settings_saves.save(self.settings.clone()) else {
            return Vec::new();
        };
        self.settings_job = self.settings_job.wrapping_add(1);
        vec![PuzzleEffect::SaveSettings(SettingsSaveRequest::new(
            self.settings_job,
            write.into_value(),
            store,
        ))]
    }

    pub(super) fn apply_settings_save_result(
        &mut self,
        result: SettingsSaveResult,
    ) -> Vec<PuzzleEffect> {
        if result.job != self.settings_job {
            return Vec::new();
        }
        let succeeded = result.outcome.is_ok();
        if let Err(error) = result.outcome {
            self.tab_error = Some(error);
        }
        match self.settings_saves.finished(succeeded) {
            Next::Write(write) => {
                let Some(store) = self.store.clone() else {
                    return Vec::new();
                };
                self.settings_job = self.settings_job.wrapping_add(1);
                vec![PuzzleEffect::SaveSettings(SettingsSaveRequest::new(
                    self.settings_job,
                    write.into_value(),
                    store,
                ))]
            }
            Next::Done => {
                if succeeded
                    && matches!(self.tab_error, Some(SolvePuzzlesError::SettingsStorage(_)))
                {
                    self.tab_error = None;
                }
                Vec::new()
            }
            Next::Failed(_) => Vec::new(),
        }
    }

    pub(super) fn apply_analyse(&mut self) -> Vec<PuzzleEffect> {
        let Some(puzzle) = self.current() else {
            self.tab_error = Some(SolvePuzzlesError::NoPuzzle);
            return Vec::new();
        };
        match build_puzzle_pgn(puzzle) {
            Ok(pgn) => {
                self.tab_error = None;
                vec![PuzzleEffect::OpenGame { pgn }]
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    pub(super) fn apply_delete(&mut self) -> Vec<PuzzleEffect> {
        match self.request_delete() {
            Ok(request) => {
                self.loading_delete = true;
                self.tab_error = None;
                self.last_attempt = None;
                self.opponent_moving = false;
                self.opponent_move_at = None;
                self.queued_move = None;
                self.solution_cursor = None;
                vec![PuzzleEffect::Delete(request)]
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    pub(super) fn apply_delete_result_action(
        &mut self,
        result: super::DeletePuzzleResult,
    ) -> Vec<PuzzleEffect> {
        let current = result.job == self.delete_job;
        let outcome = self.apply_delete_result(result);
        if current {
            self.loading_delete = false;
        }
        match outcome {
            Ok(()) => {
                self.tab_error = None;
                Vec::new()
            }
            Err(error) => {
                self.tab_error = Some(error);
                Vec::new()
            }
        }
    }

    pub(super) fn apply_save_now(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        match self.take_flush_request() {
            Ok(Some(request)) => {
                self.save_retry_at = None;
                vec![PuzzleEffect::Write(request)]
            }
            Ok(None) => {
                if !self.is_session_pending() {
                    self.save_error = None;
                    self.save_retry_at = None;
                }
                Vec::new()
            }
            Err(error) => self.record_save_error(error, now),
        }
    }

    pub(super) fn apply_timer(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        let mut effects = Vec::new();
        if self.opponent_moving
            && self
                .opponent_move_at
                .is_some_and(|at| now >= at + OPPONENT_MOVE_MS)
        {
            effects.extend(self.apply_finish_opponent(now));
        }
        if let Some(at) = self.wrong_move_at
            && now >= at + WRONG_MOVE_MS
        {
            drop(self.replay_after_wrong(now));
        }
        let retry_due = self.save_error.is_some() && self.save_retry_at.is_some_and(|at| now >= at);
        if retry_due {
            effects.extend(self.apply_save_now(now));
            return effects;
        }
        match self.take_session_write_request(now) {
            Ok(Some(request)) => effects.push(PuzzleEffect::Write(request)),
            Ok(None) => {}
            Err(error) => {
                self.save_error = Some(error);
                self.save_retry_at = Some(now + SAVE_RETRY_MS);
            }
        }
        effects
    }

    pub(super) fn replay_after_wrong(&mut self, now: Duration) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_mut().ok_or(SolvePuzzlesError::NoDatabase)?;
        open.session.take_back_wrong_move()?;
        self.last_attempt = open.session.state().attempt().cloned();
        self.wrong_move_at = None;
        self.solution_cursor = None;
        self.opponent_moving = false;
        self.opponent_move_at = None;
        self.queued_move = None;
        self.elapsed_base = Duration::ZERO;
        self.started_at = Some(now);
        self.last_elapsed_ms = 0;
        self.writer.changed(None);
        Ok(())
    }

    pub(super) fn apply_close(&mut self, now: Duration) -> Vec<PuzzleEffect> {
        self.close_database();
        self.loading_open = false;
        self.loading_next = false;
        self.last_attempt = None;
        self.opponent_moving = false;
        self.opponent_move_at = None;
        self.queued_move = None;
        self.wrong_move_at = None;
        self.solution_cursor = None;
        self.started_at = None;
        self.elapsed_base = Duration::ZERO;
        match self.take_flush_request() {
            Ok(Some(request)) => vec![PuzzleEffect::Write(request)],
            Ok(None) => Vec::new(),
            Err(error) => self.record_save_error(error, now),
        }
    }

    pub(super) fn apply_write_result(
        &mut self,
        result: super::SessionWriteResult,
        now: Duration,
    ) -> Vec<PuzzleEffect> {
        match self.take_session_write_result(result) {
            Ok(true) => {
                self.save_error = None;
                self.save_retry_at = None;
            }
            Ok(false) => {}
            Err(error) => {
                let first = self.save_error.is_none();
                self.save_error = Some(error);
                self.save_retry_at = first.then(|| now + SAVE_RETRY_MS);
            }
        }
        Vec::new()
    }

    pub(super) fn record_save_error(
        &mut self,
        error: SolvePuzzlesError,
        now: Duration,
    ) -> Vec<PuzzleEffect> {
        let first = self.save_error.is_none();
        self.save_error = Some(error);
        self.save_retry_at = first.then(|| now + SAVE_RETRY_MS);
        Vec::new()
    }

    /// The single next deadline the owner must serve, even while hidden.
    pub fn next_deadline(&self) -> Option<Duration> {
        let mut due: Option<Duration> = None;
        let mut consider = |at: Duration| {
            due = Some(due.map_or(at, |current| current.min(at)));
        };
        if self.opponent_moving
            && let Some(at) = self.opponent_move_at
        {
            consider(at.saturating_add(OPPONENT_MOVE_MS));
        }
        if let Some(at) = self.wrong_move_at {
            consider(at.saturating_add(WRONG_MOVE_MS));
        }
        if let Some(at) = self.session_save_deadline() {
            consider(at);
        }
        if self.save_error.is_some()
            && let Some(at) = self.save_retry_at
        {
            consider(at);
        }
        for closed in &self.closed_sessions {
            if closed.bytes.is_some()
                && !closed.writer.is_writing()
                && let Some(at) = closed.retry_at
            {
                consider(at);
            }
        }
        due
    }
}
