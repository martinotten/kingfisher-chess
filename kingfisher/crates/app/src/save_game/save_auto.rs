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

/// The shared queue and port used to write a due auto-save.
pub struct SaveIo<'a> {
    /// Per-file serialized save service.
    pub service: &'a SaveService,
    /// Blocking file port.
    pub port: &'a dyn SaveFilePort,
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

    /// Whether failure or a conflict paused automatic retries.
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Enables or disables auto-save and persists the setting. Disabling
    /// drops a pending debounce; the tab simply stays unsaved.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn set_enabled(
        &mut self,
        store: &dyn ChoiceStore,
        enabled: bool,
    ) -> Result<(), StoreError> {
        let next = AutoSaveSetting { enabled };
        next.save(store)?;
        self.setting = next;
        if !enabled {
            self.cancel();
        }
        Ok(())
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

    /// Runs a due auto-save, building the request from the current game state.
    pub fn save_due<F>(&mut self, io: &SaveIo<'_>, now: Duration, build: F) -> Option<AutoSaveEvent>
    where
        F: FnOnce() -> Option<SaveRequest>,
    {
        if !self.take_due(now) {
            return None;
        }
        let request = build()?;
        let revision = request.revision;
        Some(self.observe(revision, io.service.save(io.port, request)))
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
