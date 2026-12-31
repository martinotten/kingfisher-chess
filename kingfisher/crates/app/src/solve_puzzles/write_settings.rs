//! One blocking write of the puzzle settings.

use std::sync::Arc;

use crate::remember_choice::ChoiceStore;

use super::error::SolvePuzzlesError;
use super::store_settings::PuzzleSettings;

/// A request to store one validated settings value.
pub struct SettingsSaveRequest {
    pub(super) job: u64,
    pub(super) settings: PuzzleSettings,
    pub(super) store: Arc<dyn ChoiceStore>,
}

/// Result of one settings write.
pub struct SettingsSaveResult {
    pub(super) job: u64,
    pub(super) outcome: Result<(), SolvePuzzlesError>,
}

impl SettingsSaveRequest {
    pub(super) fn new(job: u64, settings: PuzzleSettings, store: Arc<dyn ChoiceStore>) -> Self {
        Self {
            job,
            settings,
            store,
        }
    }

    /// Writes the settings to the choice store.
    pub fn run(self) -> SettingsSaveResult {
        let outcome = self
            .settings
            .save(self.store.as_ref())
            .map_err(|error| SolvePuzzlesError::SettingsStorage(error.to_string()));
        SettingsSaveResult {
            job: self.job,
            outcome,
        }
    }
}
