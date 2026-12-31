//! Read-only use tracking shared with rename and remove checks.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::{PathSlot, lock, registry};

/// Keeps a read-only search visible in the per-path registry until dropped.
pub(crate) struct ReadOnlyLease {
    _slot: Arc<PathSlot>,
}

impl ReadOnlyLease {
    /// Starts one read-only use of the database behind `slot`.
    pub(super) fn new(slot: Arc<PathSlot>) -> Self {
        Self { _slot: slot }
    }
}

/// Whether a search, import, export or open handle currently uses `path`.
pub(super) fn is_database_in_use(path: &Path) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let registry = lock(registry());
    registry
        .get(&canonical)
        .is_some_and(|slot| slot.strong_count() > 0)
}

/// Waits until nobody uses `path`, for as long as a short reading takes.
///
/// Kingfisher reads lists and statistics on its own. Whoever changes a file cannot know about
/// that, so only a longer use is worth a message. Returns false when the file is still in use.
pub(crate) fn wait_until_unused(path: &Path) -> bool {
    const STEP: Duration = Duration::from_millis(20);
    const STEPS: usize = 100;
    for _ in 0..STEPS {
        if !is_database_in_use(path) {
            return true;
        }
        std::thread::sleep(STEP);
    }
    !is_database_in_use(path)
}

#[cfg(test)]
mod tests {
    use duckdb::Connection;

    use super::super::super::{open_database, store_schema};
    use super::super::open_read_only_for_search;
    use super::*;

    #[test]
    fn a_file_is_busy_exactly_while_a_search_or_a_handle_uses_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.duckdb");
        assert!(!is_database_in_use(&path), "a missing file");
        let connection = Connection::open(&path).unwrap();
        store_schema::create_schema(&connection, "A", "").unwrap();
        connection.close().unwrap();
        let first = open_read_only_for_search(&path).unwrap();
        let second = open_read_only_for_search(&path).unwrap();
        assert!(is_database_in_use(&path));
        drop(first);
        assert!(is_database_in_use(&path), "the second search still reads");
        drop(second);
        assert!(!is_database_in_use(&path));
        let handle = open_database(&path).unwrap();
        assert!(is_database_in_use(&path));
        drop(handle);
        assert!(!is_database_in_use(&path));
    }
}
