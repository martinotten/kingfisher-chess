//! Import a Lichess puzzle CSV into a puzzle database.

mod describe_request;
mod error;
mod port;
mod report_update;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use tokio::runtime::Handle;

use crate::run_jobs::{JobSlot, Reporter, Updates};

pub use describe_request::{
    ImportProgress, ImportRequest, ImportSummary, InvalidLine, InvalidLineReason,
};
pub use error::ImportPuzzlesError;
pub use port::{ImportEvent, ImportJob, ImportPuzzlesPort};
pub use report_update::ImportUpdate;

/// Starts puzzle imports and owns their job state.
pub struct ImportPuzzlesFlow {
    port: Arc<dyn ImportPuzzlesPort>,
    slot: JobSlot<ImportUpdate>,
}

impl ImportPuzzlesFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn ImportPuzzlesPort>) -> Self {
        Self {
            port,
            slot: JobSlot::new(),
        }
    }

    /// Checks `request` and starts importing in a blocking job.
    ///
    /// # Errors
    ///
    /// Returns an error without starting work when the request is invalid.
    pub fn start(
        &mut self,
        runtime: &Handle,
        request: ImportRequest,
    ) -> Result<Updates<ImportUpdate>, ImportPuzzlesError> {
        validate_request(&request)?;
        let port = Arc::clone(&self.port);
        Ok(self.slot.start_blocking(runtime, move |cancel, reporter| {
            let result = {
                let mut on_event = |event| report_event(&event, &reporter);
                port.import_puzzles(ImportJob {
                    request: &request,
                    cancel: &cancel,
                    on_event: &mut on_event,
                })
            };
            reporter.report(ImportUpdate::Finished(result));
        }))
    }

    /// Cancels the running job, if any.
    pub fn cancel(&mut self) {
        self.slot.cancel();
    }

    /// Whether an import job is running.
    pub fn is_running(&self) -> bool {
        self.slot.is_running()
    }
}

fn report_event(event: &ImportEvent, reporter: &Reporter<ImportUpdate>) {
    match event {
        ImportEvent::Progress(progress) => {
            reporter.report_latest(ImportUpdate::Progress(*progress));
        }
        ImportEvent::InvalidLine(line) => reporter.report(ImportUpdate::InvalidLine(*line)),
    }
}

fn validate_request(request: &ImportRequest) -> Result<(), ImportPuzzlesError> {
    let target_ok = request
        .target
        .file_name()
        .is_some_and(|name| !name.is_empty());
    let source_ok = request
        .source
        .file_name()
        .is_some_and(|name| !name.is_empty());
    if target_ok && source_ok {
        Ok(())
    } else {
        Err(ImportPuzzlesError::InvalidTarget)
    }
}
