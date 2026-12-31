//! Remembers which database the explorer searches.

use std::path::{Path, PathBuf};

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

/// Key under which the explorer database is remembered.
pub const DATABASE_KEY: &str = "explore_position.database";

fn database_choice() -> Choice<Option<PathBuf>> {
    Choice::new(DATABASE_KEY, |path: &Option<PathBuf>| {
        path.as_ref()
            .is_none_or(|path| !path.as_os_str().is_empty())
    })
}

/// Reads the remembered explorer database; invalid or missing values yield `None`.
pub fn load_database(store: &dyn ChoiceStore) -> (Option<PathBuf>, bool) {
    database_choice().read(store)
}

/// Stores the explorer database so it survives a restart.
///
/// # Errors
///
/// Returns a [`StoreError`] when the path is empty or cannot be stored.
pub fn save_database(store: &dyn ChoiceStore, path: &Path) -> Result<(), StoreError> {
    if path.as_os_str().is_empty() {
        return Err(StoreError::Invalid);
    }
    database_choice().write(store, &Some(path.to_path_buf()))
}
