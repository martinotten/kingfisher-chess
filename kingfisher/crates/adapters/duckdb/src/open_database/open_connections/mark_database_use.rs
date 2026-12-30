//! Read-only use tracking shared with rename and remove checks.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use super::{PathSlot, lock, registry};

/// Keeps a read-only search visible in the per-path registry until dropped.
pub(crate) struct ReadOnlyLease {
    pub(super) slot: Arc<PathSlot>,
}

impl ReadOnlyLease {
    /// Starts one read-only use of the database behind `slot`.
    pub(super) fn new(slot: Arc<PathSlot>) -> Self {
        slot.readers.fetch_add(1, Ordering::SeqCst);
        Self { slot }
    }
}

impl Drop for ReadOnlyLease {
    fn drop(&mut self) {
        self.slot.readers.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether a search, import, export or open handle currently uses `path`.
pub(crate) fn is_database_in_use(path: &Path) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let mut registry = lock(registry());
    registry.retain(|_, weak| weak.strong_count() > 0);
    let Some(slot) = registry.get(&canonical).and_then(Weak::upgrade) else {
        return false;
    };
    if slot.readers.load(Ordering::SeqCst) > 0 {
        return true;
    }
    lock(&slot.current).upgrade().is_some()
}
