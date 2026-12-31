//! Ordered background saving of practice progress.

use std::sync::Arc;

use super::super::error::PracticeError;
use super::super::open_repertoire::OpenedRepertoire;
use super::super::port::PracticeStore;
use super::super::schedule_progress::RepertoireProgress;
use super::{PracticeFlow, PracticeSaveState};

/// A sendable progress snapshot handed to a background save job.
pub struct PracticeSaveRequest {
    pub(super) order: u64,
    pub(super) version: u64,
    pub(super) repertoire: OpenedRepertoire,
    pub(super) progress: RepertoireProgress,
}

impl PracticeSaveRequest {
    /// The rising write order of this request.
    pub const fn order(&self) -> u64 {
        self.order
    }

    /// The progress snapshot this request writes.
    pub const fn progress(&self) -> &RepertoireProgress {
        &self.progress
    }

    /// Writes the snapshot through the blocking store on a background thread.
    pub fn run(self, store: &dyn PracticeStore) -> PracticeSaveResult {
        let outcome = self
            .repertoire
            .save_progress(store, &self.progress)
            .map_err(Arc::new);
        PracticeSaveResult {
            order: self.order,
            version: self.version,
            outcome,
        }
    }
}

/// The result of one background progress write, taken in on the UI thread.
#[derive(Clone, Debug)]
pub struct PracticeSaveResult {
    pub(super) order: u64,
    pub(super) version: u64,
    pub(super) outcome: Result<(), Arc<PracticeError>>,
}

impl PracticeSaveResult {
    /// The rising write order this result answers.
    pub const fn order(&self) -> u64 {
        self.order
    }
}

pub(super) struct InFlightSave {
    pub(super) order: u64,
    pub(super) version: u64,
}

impl PracticeFlow {
    /// Takes the next progress write when a save is due and no write is running.
    pub fn take_save_request(&mut self) -> Option<PracticeSaveRequest> {
        if !matches!(self.view.save, PracticeSaveState::Saving) {
            return None;
        }
        self.build_save_request()
    }

    /// Whether new answers wait to be written.
    pub const fn is_save_due(&self) -> bool {
        self.unsaved && matches!(self.view.save, PracticeSaveState::Saving)
    }

    /// Takes one explicit save attempt for closing a tab or the window.
    pub fn take_closing_save_request(&mut self) -> Option<PracticeSaveRequest> {
        self.build_save_request()
    }

    fn build_save_request(&mut self) -> Option<PracticeSaveRequest> {
        if self.in_flight.is_some() || !self.unsaved {
            return None;
        }
        let order = self.next_order;
        self.next_order = self.next_order.saturating_add(1);
        let version = self.progress_version;
        self.in_flight = Some(InFlightSave { order, version });
        self.view.save = PracticeSaveState::Saving;
        Some(PracticeSaveRequest {
            order,
            version,
            repertoire: self.opened.clone(),
            progress: self.opened.progress.clone(),
        })
    }

    /// Why the last answers could not be written.
    pub const fn save_error(&self) -> Option<&Arc<PracticeError>> {
        match &self.view.save {
            PracticeSaveState::Failed(error) => Some(error),
            PracticeSaveState::Idle | PracticeSaveState::Saving | PracticeSaveState::Saved => None,
        }
    }

    /// Takes in a finished write; stale orders and superseded snapshots are ignored.
    pub fn take_save_result(&mut self, result: PracticeSaveResult) {
        let Some(in_flight) = self.in_flight.take() else {
            return;
        };
        if result.order != in_flight.order || result.version != in_flight.version {
            self.in_flight = Some(in_flight);
            return;
        }
        if self.progress_version != in_flight.version {
            self.view.save = PracticeSaveState::Saving;
            return;
        }
        match result.outcome {
            Ok(()) => {
                self.unsaved = false;
                self.view.save = PracticeSaveState::Saved;
            }
            Err(error) => {
                self.view.save = PracticeSaveState::Failed(error);
                self.cancel_after_save_failure();
            }
        }
    }

    /// Gives up a write whose background work ended without a result.
    pub fn save_stopped(&mut self) {
        if self.in_flight.take().is_some() {
            self.view.save = PracticeSaveState::Failed(Arc::new(PracticeError::Stopped));
            self.cancel_after_save_failure();
        }
    }

    pub(super) fn retry_save(&mut self) {
        if matches!(self.view.save, PracticeSaveState::Failed(_)) {
            self.view.save = PracticeSaveState::Saving;
        }
    }
}
