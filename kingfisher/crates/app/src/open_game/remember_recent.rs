//! Bounded recent file list stored through the remember-choice rule.

use std::path::{Path, PathBuf};

use serde::de::{Deserialize, Deserializer};
use serde::ser::{Serialize, Serializer};

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

use super::port::GameFileReader;

/// Key under which the recent file list is stored.
pub const RECENT_KEY: &str = "open_game.recent_files";

/// Maximum number of remembered files.
pub const RECENT_LIMIT: usize = 10;

/// A recent file with whether it can currently be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentEntry {
    /// Stored path.
    pub path: PathBuf,
    /// Whether the path is currently a regular file.
    pub available: bool,
}

/// A bounded, most-recent-first list of PGN files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentFiles {
    paths: Vec<PathBuf>,
}

impl Serialize for RecentFiles {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        crate::locate_game::serialize_paths(&self.paths, serializer)
    }
}

impl<'de> Deserialize<'de> for RecentFiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self {
            paths: crate::locate_game::deserialize_paths(deserializer)?,
        })
    }
}

impl RecentFiles {
    /// Reads the list from `store`. The flag is true when an unreadable or
    /// invalid stored value was replaced by the default.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        choice().read(store)
    }

    /// Stores the list.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        choice().write(store, self)
    }

    /// Moves `path` to the front of the in-memory list without touching the store.
    pub fn remember(&mut self, path: PathBuf) {
        self.paths.retain(|candidate| candidate != &path);
        self.paths.insert(0, path);
        self.paths.truncate(RECENT_LIMIT);
    }

    /// Moves `path` to the front, deduplicating it and trimming to the limit.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn record(&mut self, path: PathBuf, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.remember(path);
        self.save(store)
    }

    /// Removes `path` from the list.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn remove(&mut self, path: &Path, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.paths.retain(|candidate| candidate != path);
        self.save(store)
    }

    /// Stored paths in display order.
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    /// Rewrites remembered paths below a renamed file or folder.
    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        for path in &mut self.paths {
            if let Some(renamed) = crate::locate_game::remap_path(path, from, to) {
                *path = renamed;
            }
        }
    }

    /// Entries in display order, with missing files kept but marked unavailable.
    ///
    /// This performs one blocking file check per path through `port` and must
    /// only be called from a background job, never on the UI thread.
    pub fn entries(&self, port: &dyn GameFileReader) -> Vec<RecentEntry> {
        self.paths
            .iter()
            .map(|path| RecentEntry {
                path: path.clone(),
                available: port.is_file(path),
            })
            .collect()
    }
}

fn choice() -> Choice<RecentFiles> {
    Choice::new(RECENT_KEY, |files: &RecentFiles| {
        files.paths.len() <= RECENT_LIMIT
            && files.paths.iter().all(|path| !path.as_os_str().is_empty())
    })
}
