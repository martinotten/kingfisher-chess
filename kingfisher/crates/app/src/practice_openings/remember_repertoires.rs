//! Remembering practised repertoires and how their cards are presented.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use super::play_session::SessionMode;
use super::practice_flow::PracticeFlow;
use crate::locate_game::{deserialize_path, remap_path, serialize_path};
use crate::remember_choice::{Choice, ChoiceStore, StoreError};

/// Key under which the practice settings are stored.
pub const SETTINGS_KEY: &str = "practice_openings.settings";

/// Maximum number of remembered repertoires.
pub const RECENT_LIMIT: usize = 10;

/// A repertoire practised before, with the side trained last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentRepertoire {
    #[serde(
        serialize_with = "serialize_path",
        deserialize_with = "deserialize_path"
    )]
    path: PathBuf,
    black: bool,
}

impl RecentRepertoire {
    /// Path of the repertoire file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The side trained last.
    pub const fn color(&self) -> Color {
        if self.black {
            Color::Black
        } else {
            Color::White
        }
    }
}

/// Remembered practice settings; they belong only to practising openings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PracticeSettings {
    pub(super) mode: SessionMode,
    pub(super) auto_next: bool,
    recent: Vec<RecentRepertoire>,
}

impl Default for PracticeSettings {
    fn default() -> Self {
        Self {
            mode: SessionMode::default(),
            auto_next: true,
            recent: Vec::new(),
        }
    }
}

impl PracticeSettings {
    /// Reads the settings. The flag is true when an unreadable value was replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        choice().read(store)
    }

    /// Stores the settings.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        choice().write(store, self)
    }

    /// Repertoires practised before, the last one first.
    pub fn recent(&self) -> &[RecentRepertoire] {
        &self.recent
    }

    /// The side trained last with the repertoire at `path`.
    pub fn color_of(&self, path: &Path) -> Option<Color> {
        let known = self.recent.iter().find(|entry| entry.path == path)?;
        Some(known.color())
    }

    /// Puts the repertoire at `path` first.
    pub fn remember(&mut self, path: &Path, color: Color) {
        self.forget(path);
        let path = path.to_path_buf();
        let black = color == Color::Black;
        self.recent.insert(0, RecentRepertoire { path, black });
        self.recent.truncate(RECENT_LIMIT);
    }

    /// Takes the repertoire at `path` off the list; the file stays.
    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|entry| entry.path != path);
    }

    /// Follows a renamed file or folder.
    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        for entry in &mut self.recent {
            if let Some(renamed) = remap_path(&entry.path, from, to) {
                entry.path = renamed;
            }
        }
    }

    /// Takes over how the open repertoire is practised now.
    pub fn adopt(&mut self, flow: &PracticeFlow) {
        let (mode, auto_next) = flow.options();
        self.mode = mode;
        self.auto_next = auto_next;
        if self.color_of(flow.path()) != Some(flow.color()) {
            self.remember(flow.path(), flow.color());
        }
    }
}

fn choice() -> Choice<PracticeSettings> {
    Choice::new(SETTINGS_KEY, |settings: &PracticeSettings| {
        settings.recent.len() <= RECENT_LIMIT
            && settings
                .recent
                .iter()
                .all(|entry| !entry.path.as_os_str().is_empty())
    })
}
