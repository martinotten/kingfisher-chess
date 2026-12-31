//! The debounced auto-save setting and its time-driven queue.

use std::time::Duration;

use kingfisher_domain::edit_tree::Revision;

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

use super::error::{SaveGameError, SaveOutcome, SavedGame};
use super::port::SaveFilePort;
use super::run_save::SaveService;
use super::save_request::SaveRequest;

/// Key of the auto-save setting in the choice store.
pub const AUTO_SAVE_KEY: &str = "save_game.auto_save";

/// Debounce interval before an edit is written automatically.
pub const AUTO_SAVE_DEBOUNCE_MS: u64 = 1000;

/// The user's auto-save preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct AutoSaveSetting {
    /// Whether edits are saved automatically.
    pub enabled: bool,
}

impl Default for AutoSaveSetting {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl AutoSaveSetting {
    /// Reads the setting, replacing an unreadable value with the default.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        Choice::new(AUTO_SAVE_KEY, |_: &Self| true).read(store)
    }

    /// Stores the setting.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        Choice::new(AUTO_SAVE_KEY, |_: &Self| true).write(store, self)
    }
}

/// The result of running a due auto-save.
#[derive(Debug)]
pub enum AutoSaveEvent {
    /// The revision was written through the shared save queue.
    Saved(SavedGame),
    /// The user has to answer a conflict or limitation.
    NeedsDecision {
        /// Revision that was being saved.
        revision: Revision,
        /// Question for the user.
        error: SaveGameError,
    },
    /// The background write failed; auto-save pauses until resolved.
    Failed {
        /// Revision that was being saved.
        revision: Revision,
        /// Failure reported by the port.
        error: SaveGameError,
    },
}

/// A sendable save request produced by the debounce on the UI thread.
pub struct AutoSaveRequest {
    request: SaveRequest,
}

impl AutoSaveRequest {
    /// The snapshot and target of this request.
    pub const fn request(&self) -> &SaveRequest {
        &self.request
    }

    /// Runs the request through the shared save service on any thread.
    pub fn run(self, service: &SaveService, port: &dyn SaveFilePort) -> AutoSaveResult {
        let revision = self.request.revision;
        let outcome = service.save(port, self.request);
        AutoSaveResult { revision, outcome }
    }
}

/// The result of running one [`AutoSaveRequest`], taken in on the UI thread.
pub struct AutoSaveResult {
    revision: Revision,
    outcome: Result<SaveOutcome, SaveGameError>,
}

impl AutoSaveResult {
    /// Revision the request was built from.
    pub const fn revision(&self) -> Revision {
        self.revision
    }
}

/// Per-tab debounce state that writes through the shared [`SaveService`].
pub struct AutoSave {
    setting: AutoSaveSetting,
    debounce: Duration,
    due_at: Option<Duration>,
    paused: bool,
}

impl AutoSave {
    /// Creates auto-save with the standard debounce interval.
    pub fn new(setting: AutoSaveSetting) -> Self {
        Self::with_debounce(setting, Duration::from_millis(AUTO_SAVE_DEBOUNCE_MS))
    }

    /// Creates auto-save with an explicit debounce interval.
    pub fn with_debounce(setting: AutoSaveSetting, debounce: Duration) -> Self {
        Self {
            setting,
            debounce,
            due_at: None,
            paused: false,
        }
    }

    /// Reads the setting and builds the queue from it.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        let (setting, replaced) = AutoSaveSetting::load(store);
        (Self::new(setting), replaced)
    }

    /// The current setting.
    pub const fn setting(&self) -> AutoSaveSetting {
        self.setting
    }

    /// Whether a save is waiting for its debounce deadline.
    pub const fn is_pending(&self) -> bool {
        self.due_at.is_some()
    }

    /// The next debounce deadline, or `None` when nothing will be saved.
    pub fn deadline(&self) -> Option<Duration> {
        if self.paused || !self.setting.enabled {
            return None;
        }
        self.due_at
    }

    /// Whether the debounce deadline has been reached.
    pub fn is_due(&self, now: Duration) -> bool {
        !self.paused && self.setting.enabled && self.due_at.is_some_and(|due| now >= due)
    }

    /// Pauses automatic retries after a failure or conflict.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Whether failure or a conflict paused automatic retries.
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Enables or disables auto-save in this tab state. Disabling drops a
    /// pending debounce; the tab simply stays unsaved. Storing the user's
    /// preference is a separate step through [`AutoSaveSetting::save`].
    pub fn set_enabled(&mut self, enabled: bool) {
        self.setting = AutoSaveSetting { enabled };
        if !enabled {
            self.cancel();
        }
    }

    /// Re-enables automatic retries after the user resolved a conflict.
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// Marks an edit at `now`. The first edit starts the debounce; later
    /// edits before the deadline share that deadline so a crash loses at most
    /// one debounce interval. The request itself is built when it is due.
    pub fn schedule(&mut self, now: Duration) {
        if !self.setting.enabled {
            return;
        }
        if self.due_at.is_none() {
            self.due_at = Some(now.saturating_add(self.debounce));
        }
    }

    /// Drops a pending deadline without writing.
    pub fn cancel(&mut self) {
        self.due_at = None;
    }

    /// Whether the debounce deadline has been reached.
    pub fn take_due(&mut self, now: Duration) -> bool {
        if self.paused || !self.setting.enabled {
            return false;
        }
        let Some(due) = self.due_at else {
            return false;
        };
        if now < due {
            return false;
        }
        self.due_at = None;
        true
    }

    /// Takes a sendable request when a save is due, without any file I/O.
    pub fn take_save_request<F>(&mut self, now: Duration, build: F) -> Option<AutoSaveRequest>
    where
        F: FnOnce() -> Option<SaveRequest>,
    {
        if !self.take_due(now) {
            return None;
        }
        build().map(|request| AutoSaveRequest { request })
    }

    /// Takes in a finished background save and returns what the UI reacts to.
    pub fn take_result(&mut self, result: AutoSaveResult) -> AutoSaveEvent {
        self.observe(result.revision, result.outcome)
    }

    fn observe(
        &mut self,
        revision: Revision,
        outcome: Result<SaveOutcome, SaveGameError>,
    ) -> AutoSaveEvent {
        match outcome {
            Ok(SaveOutcome::Saved(saved)) => AutoSaveEvent::Saved(saved),
            Ok(SaveOutcome::NeedsDecision(error)) => {
                self.paused = true;
                AutoSaveEvent::NeedsDecision { revision, error }
            }
            Err(error) => {
                self.paused = true;
                AutoSaveEvent::Failed { revision, error }
            }
        }
    }
}
