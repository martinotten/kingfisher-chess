//! Read-only use tracking shared with rename and remove checks.

use std::path::Path;
use std::sync::Arc;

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
pub(crate) fn is_database_in_use(path: &Path) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let registry = lock(registry());
    registry
        .get(&canonical)
        .is_some_and(|slot| slot.strong_count() > 0)
}
