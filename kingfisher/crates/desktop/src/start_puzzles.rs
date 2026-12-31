//! Starts puzzle imports on the desktop runtime.

use futures_util::future::BoxFuture;
use kingfisher_app::import_puzzles::{
    ImportPuzzlesError, ImportPuzzlesFlow, ImportRequest, ImportUpdate,
};
use kingfisher_app::run_jobs::Updates;
use kingfisher_ui::open_window::{ImportUpdates, PuzzleRuntime};
use tokio::runtime::Handle;

/// Runs puzzle import jobs on the runtime the desktop layer owns.
pub struct LocalPuzzleRuntime {
    runtime: Handle,
}

impl LocalPuzzleRuntime {
    /// Creates the puzzle import runtime port.
    pub fn new(runtime: Handle) -> Self {
        Self { runtime }
    }
}

struct LocalImportUpdates {
    updates: Updates<ImportUpdate>,
}

impl ImportUpdates for LocalImportUpdates {
    fn next(&mut self) -> BoxFuture<'_, Option<ImportUpdate>> {
        Box::pin(self.updates.next())
    }
}

impl PuzzleRuntime for LocalPuzzleRuntime {
    fn begin_import(
        &self,
        flow: &mut ImportPuzzlesFlow,
        job: u64,
        request: ImportRequest,
    ) -> Result<Box<dyn ImportUpdates>, ImportPuzzlesError> {
        let updates = flow.begin_job(&self.runtime, job, request)?;
        Ok(Box::new(LocalImportUpdates { updates }))
    }
}
