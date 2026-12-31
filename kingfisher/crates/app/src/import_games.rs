//! Import PGN sources into a game database.

mod describe_request;
mod error;
mod import_state;
mod port;
mod report_update;

use std::sync::Arc;

use tokio::runtime::Handle;

use crate::run_jobs::{Cancel, JobSlot, Updates};

pub use describe_request::{
    Damage, DamageKind, ImportPhase, ImportProgress, ImportRequest, ImportSummary,
};
pub use error::ImportGamesError;
pub use import_state::ImportGamesState;
pub use port::{ImportEvent, ImportGamesPort, ImportJob};
pub use report_update::ImportUpdate;

/// Starts import jobs and owns their state.
pub struct ImportGamesFlow {
    port: Arc<dyn ImportGamesPort>,
    slot: JobSlot<ImportUpdate>,
}

impl ImportGamesFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn ImportGamesPort>) -> Self {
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
    ) -> Result<Updates<ImportUpdate>, ImportGamesError> {
        validate_request(&request)?;
        let port = Arc::clone(&self.port);
        Ok(self.slot.start_blocking(runtime, move |cancel, reporter| {
            let result = {
                let mut on_event = |event| report_event(event, &reporter);
                port.import_games(ImportJob {
                    request: &request,
                    cancel: &cancel,
                    on_event: &mut on_event,
                })
            };
            reporter.report(ImportUpdate::Finished(result));
        }))
    }

    /// Validates and imports synchronously, reporting progress and damage through `on_event`.
    ///
    /// # Errors
    ///
    /// Returns a validation or database error.
    pub fn run(
        &self,
        request: &ImportRequest,
        cancel: &Cancel,
        on_event: &mut dyn FnMut(ImportEvent),
    ) -> Result<ImportSummary, ImportGamesError> {
        validate_request(request)?;
        self.port.import_games(ImportJob {
            request,
            cancel,
            on_event,
        })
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

fn report_event(event: ImportEvent, reporter: &crate::run_jobs::Reporter<ImportUpdate>) {
    match event {
        ImportEvent::Progress(progress) => {
            reporter.report_latest(ImportUpdate::Progress(progress));
        }
        ImportEvent::Damaged(damage) => {
            reporter.report(ImportUpdate::Damaged(damage));
        }
    }
}

fn validate_request(request: &ImportRequest) -> Result<(), ImportGamesError> {
    if request.sources.is_empty() {
        return Err(ImportGamesError::NoSources);
    }
    if !valid_file_name(&request.database) {
        return Err(ImportGamesError::InvalidTarget);
    }
    Ok(())
}

fn valid_file_name(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|name| !name.is_empty())
}

#[cfg(test)]
mod tests;
