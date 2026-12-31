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

/// Stores the explorer database so it survives a restart; `None` forgets it.
///
/// # Errors
///
/// Returns a [`StoreError`] when the path is empty or cannot be stored.
pub fn save_database(store: &dyn ChoiceStore, path: Option<&Path>) -> Result<(), StoreError> {
    if path.is_some_and(|path| path.as_os_str().is_empty()) {
        return Err(StoreError::Invalid);
    }
    database_choice().write(store, &path.map(Path::to_path_buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remember_choice::MemoryStore;

    #[test]
    fn the_database_is_remembered_forgotten_and_never_empty() {
        let store = MemoryStore::new();
        assert_eq!(DATABASE_KEY, "explore_position.database");
        assert_eq!(load_database(&store), (None, false));
        save_database(&store, Some(Path::new("/games.duckdb"))).expect("stored");
        assert_eq!(
            load_database(&store).0,
            Some(PathBuf::from("/games.duckdb"))
        );
        assert!(matches!(
            save_database(&store, Some(Path::new(""))),
            Err(StoreError::Invalid)
        ));
        assert_eq!(
            load_database(&store).0,
            Some(PathBuf::from("/games.duckdb"))
        );
        save_database(&store, None).expect("forgotten");
        assert_eq!(load_database(&store), (None, false));
    }
}
