//! Import a Lichess puzzle CSV into a puzzle database.

mod apply_action;
mod describe_request;
mod describe_snapshot;
mod describe_tab;
mod error;
mod port;
mod report_update;
mod run_import;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use tokio::runtime::Handle;

use self::run_import::ImportRun;
use crate::run_jobs::{JobSlot, Updates};

pub use describe_request::{
    ImportProgress, ImportRequest, ImportSummary, InvalidLine, InvalidLineReason, ListDownload,
    PuzzleSource,
};
pub use describe_tab::{
    INVALID_LINE_LIMIT, ImportAction, ImportEffect, ImportSnapshot, ImportTabPhase,
};
pub use error::ImportPuzzlesError;
pub use port::{ImportEvent, ImportJob, ImportPuzzlesPort, ListJob, PuzzleListPort};
pub use report_update::ImportUpdate;

/// Starts puzzle imports and owns their job state.
pub struct ImportPuzzlesFlow {
    pub(super) port: Arc<dyn ImportPuzzlesPort>,
    pub(super) lists: Arc<dyn PuzzleListPort>,
    pub(super) slot: JobSlot<ImportUpdate>,
    pub(super) job: u64,
    pub(super) active_job: Option<u64>,
    pub(super) source: Option<PuzzleSource>,
    pub(super) target: Option<PathBuf>,
    pub(super) download: Option<ListDownload>,
    pub(super) phase: ImportTabPhase,
    pub(super) progress: ImportProgress,
    pub(super) invalid_lines: Arc<Vec<InvalidLine>>,
    pub(super) invalid_line_total: u64,
}

impl ImportPuzzlesFlow {
    /// Creates a flow that imports through `port` and downloads from `lists`.
    pub fn new(port: Arc<dyn ImportPuzzlesPort>, lists: Arc<dyn PuzzleListPort>) -> Self {
        Self {
            port,
            lists,
            slot: JobSlot::new(),
            job: 0,
            active_job: None,
            source: None,
            target: None,
            download: None,
            phase: ImportTabPhase::Idle,
            progress: ImportProgress::default(),
            invalid_lines: Arc::new(Vec::new()),
            invalid_line_total: 0,
        }
    }

    /// Starts the job announced by [`ImportEffect::Start`] with its number.
    ///
    /// # Errors
    ///
    /// Returns an error when the job number is stale or the request is invalid.
    pub fn begin_job(
        &mut self,
        runtime: &Handle,
        job: u64,
        request: ImportRequest,
    ) -> Result<Updates<ImportUpdate>, ImportPuzzlesError> {
        if self.active_job != Some(job) {
            return Err(ImportPuzzlesError::Cancelled);
        }
        validate_request(&request)?;
        Ok(self.start_slot(runtime, request))
    }

    /// Cancels the running job, if any.
    pub fn cancel(&mut self) {
        self.slot.cancel();
        self.download = None;
        if self.active_job.take().is_some() {
            self.phase = ImportTabPhase::Cancelled;
        }
    }

    pub(super) fn prepare_job(&mut self, request: ImportRequest) {
        self.job = self.job.wrapping_add(1);
        self.active_job = Some(self.job);
        self.download = (request.source == PuzzleSource::Lichess).then(ListDownload::default);
        self.source = Some(request.source);
        self.target = Some(request.target);
        self.progress = ImportProgress::default();
        self.invalid_lines = Arc::new(Vec::new());
        self.invalid_line_total = 0;
        self.phase = ImportTabPhase::Importing;
    }

    fn start_slot(&mut self, runtime: &Handle, request: ImportRequest) -> Updates<ImportUpdate> {
        let port = Arc::clone(&self.port);
        let lists = Arc::clone(&self.lists);
        let waiting = runtime.clone();
        self.slot.start_blocking(runtime, move |cancel, reporter| {
            let run = ImportRun {
                port: port.as_ref(),
                lists: lists.as_ref(),
                runtime: &waiting,
                cancel,
                reporter: Arc::new(reporter),
            };
            let result = run.import(&request);
            run.reporter.report(ImportUpdate::Finished(result));
        })
    }

    /// Returns whether this flow still has an import phase to show.
    pub fn is_idle(&self) -> bool {
        self.phase == ImportTabPhase::Idle
    }

    /// Whether an import job is running.
    pub fn is_running(&self) -> bool {
        self.slot.is_running()
    }
}

pub(super) fn validate_request(request: &ImportRequest) -> Result<(), ImportPuzzlesError> {
    let target_ok = request
        .target
        .file_name()
        .is_some_and(|name| !name.is_empty());
    let source_ok = match &request.source {
        PuzzleSource::File(path) => path.file_name().is_some_and(|name| !name.is_empty()),
        PuzzleSource::Lichess => true,
    };
    if target_ok && source_ok {
        Ok(())
    } else {
        Err(ImportPuzzlesError::InvalidTarget)
    }
}
