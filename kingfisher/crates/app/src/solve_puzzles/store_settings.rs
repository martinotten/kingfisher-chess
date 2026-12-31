//! Remembered settings of the puzzle flow.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

use super::SolvePuzzles;
use super::describe_filter::{PuzzleFilter, RatingRange};

/// Key under which the puzzle settings are stored.
pub const SETTINGS_KEY: &str = "solve_puzzles.settings";

/// Remembered puzzle settings; they belong only to solving puzzles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PuzzleSettings {
    /// Rating range of offered puzzles.
    pub range: RatingRange,
    /// Themes every offered puzzle must carry.
    pub themes: Vec<String>,
    /// Adjust the rating range after every result.
    pub progressive: bool,
    /// Hide the rating and themes until a puzzle ends.
    pub hide_rating: bool,
    /// Jump to the next puzzle as soon as one is solved.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_next: bool,
    /// Database opened last, reopened after a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_database: Option<PathBuf>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl PuzzleSettings {
    /// The filter described by the current settings.
    pub fn filter(&self) -> PuzzleFilter {
        PuzzleFilter {
            range: self.range,
            themes: self.themes.clone(),
        }
    }

    /// Whether the settings describe a usable filter.
    pub fn is_valid(&self) -> bool {
        self.filter().is_valid()
    }

    /// Reads the settings from `store`, replacing an invalid value by the
    /// default and reporting that replacement once.
    pub fn load(store: &dyn ChoiceStore) -> SettingsLoad {
        let (settings, replaced) = settings_choice().read(store);
        SettingsLoad { settings, replaced }
    }

    /// Stores the settings under their key.
    ///
    /// # Errors
    ///
    /// Returns the store or validation error.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        settings_choice().write(store, self)
    }
}

/// Result of reading remembered puzzle settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLoad {
    /// Loaded settings with invalid values replaced by defaults.
    pub settings: PuzzleSettings,
    /// Whether a stored value was replaced.
    pub replaced: bool,
}

fn settings_choice() -> Choice<PuzzleSettings> {
    Choice::new(SETTINGS_KEY, PuzzleSettings::is_valid)
}

impl SolvePuzzles {
    /// Attaches the choice store used to persist settings from tab actions.
    pub fn with_store(mut self, store: std::sync::Arc<dyn ChoiceStore>) -> Self {
        self.store = Some(store);
        self
    }

    /// Attaches the choice store used to persist settings from tab actions.
    pub fn attach_store(&mut self, store: std::sync::Arc<dyn ChoiceStore>) {
        self.store = Some(store);
    }

    /// Reads remembered settings into the flow without touching the session.
    pub fn load_settings(&mut self, store: &dyn ChoiceStore) -> SettingsLoad {
        let loaded = PuzzleSettings::load(store);
        if loaded.settings.filter() != self.settings.filter() {
            self.filter_epoch = self.filter_epoch.wrapping_add(1);
        }
        self.settings = loaded.settings.clone();
        loaded
    }

    /// Stores the current settings.
    ///
    /// # Errors
    ///
    /// Returns the store error when the choice cannot be written.
    pub fn save_settings(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.settings.save(store)
    }
}
