//! Keeps the log of the last session of each engine, also after the session failed.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use crate::run_engine::{EngineId, EngineLog, EngineLogEntry};

/// The newest log of every engine of one analysis.
#[derive(Default)]
pub(super) struct SessionLogs(Mutex<BTreeMap<EngineId, EngineLog>>);

impl SessionLogs {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<EngineId, EngineLog>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn keep(&self, engine: EngineId, log: EngineLog) {
        self.lock().insert(engine, log);
    }

    pub(super) fn entries(&self, engine: &EngineId) -> Vec<EngineLogEntry> {
        let log = self.lock().get(engine).cloned();
        log.map(|log| log.entries()).unwrap_or_default()
    }
}
