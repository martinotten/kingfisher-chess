//! Immutable snapshots of the import tab.

use std::sync::Arc;

use super::ImportPuzzlesFlow;
use super::describe_tab::{ImportSnapshot, ImportTabPhase};

impl ImportPuzzlesFlow {
    /// The complete immutable value the view draws for the import tab.
    pub fn snapshot(&self) -> Arc<ImportSnapshot> {
        Arc::new(ImportSnapshot {
            job: self.job,
            phase: self.phase.clone(),
            source: self.source.clone(),
            target: self.target.clone(),
            download: self.download,
            progress: self.progress,
            invalid_lines: Arc::clone(&self.invalid_lines),
        })
    }

    /// Whether an import job is currently running.
    pub const fn is_importing(&self) -> bool {
        matches!(self.phase, ImportTabPhase::Importing)
    }
}
