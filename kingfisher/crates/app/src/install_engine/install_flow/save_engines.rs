//! Ordered persistence of the installed engine list.

use super::super::install_engines::InstalledEngines;
use super::describe_download::InstallEngineFlow;
use crate::remember_choice::{Next, Write};

impl InstallEngineFlow {
    /// Queues the installed engine list for ordered storage.
    pub fn request_save(&mut self) -> Option<Write<InstalledEngines>> {
        let engines = self.engines.clone();
        self.save.save(engines)
    }

    /// Ends one storage write and selects the next waiting write.
    pub fn save_finished(&mut self, succeeded: bool) -> Next<InstalledEngines> {
        self.save.finished(succeeded)
    }

    /// Retries a failed engine list write.
    pub fn retry_save(&mut self) -> Option<Write<InstalledEngines>> {
        self.save.retry()
    }

    /// Retries a failed engine list write once during closing.
    pub fn retry_save_for_close(&mut self) -> Option<Write<InstalledEngines>> {
        self.save.retry_for_close()
    }

    /// Whether no engine list write is running or waiting.
    pub fn save_settled(&self) -> bool {
        self.save.is_settled()
    }
}
