//! The work of one import job: download the list if needed, then store its puzzles.

use std::path::Path;
use std::sync::Arc;

use tokio::runtime::Handle;

use super::describe_request::{ImportRequest, ImportSummary, PuzzleSource};
use super::error::ImportPuzzlesError;
use super::port::{ImportEvent, ImportJob, ImportPuzzlesPort, ListJob, PuzzleListPort};
use super::report_update::ImportUpdate;
use crate::allow_network::RequestError;
use crate::run_jobs::{Cancel, Reporter};

/// Extension of the list while it is needed; the importer recognises `.zst`.
const LIST_EXTENSION: &str = "download.csv.zst";

/// One import on a thread that may block.
pub(super) struct ImportRun<'a> {
    pub(super) port: &'a dyn ImportPuzzlesPort,
    pub(super) lists: &'a dyn PuzzleListPort,
    pub(super) runtime: &'a Handle,
    pub(super) cancel: Cancel,
    pub(super) reporter: Arc<Reporter<ImportUpdate>>,
}

impl ImportRun<'_> {
    pub(super) fn import(
        &self,
        request: &ImportRequest,
    ) -> Result<ImportSummary, ImportPuzzlesError> {
        match &request.source {
            PuzzleSource::File(source) => self.store(source, &request.target),
            PuzzleSource::Lichess => self.import_from_lichess(&request.target),
        }
    }

    fn import_from_lichess(&self, target: &Path) -> Result<ImportSummary, ImportPuzzlesError> {
        let list = target.with_extension(LIST_EXTENSION);
        let reporter = Arc::clone(&self.reporter);
        self.runtime.block_on(self.lists.download(ListJob {
            target: list.clone(),
            cancel: self.cancel.clone(),
            on_progress: Arc::new(move |progress| {
                reporter.report_latest(ImportUpdate::Downloading(progress));
            }),
        }))?;
        let stored = self.store(&list, target);
        self.lists.discard(&list);
        stored.map_err(blame_download)
    }

    fn store(&self, source: &Path, target: &Path) -> Result<ImportSummary, ImportPuzzlesError> {
        self.port.import_puzzles(ImportJob {
            source,
            target,
            cancel: &self.cancel,
            on_event: &mut |event| self.report(&event),
        })
    }

    fn report(&self, event: &ImportEvent) {
        match event {
            ImportEvent::Progress(progress) => {
                self.reporter
                    .report_latest(ImportUpdate::Progress(*progress));
            }
            ImportEvent::InvalidLine(line) => {
                self.reporter.report(ImportUpdate::InvalidLine(*line));
            }
        }
    }
}

/// A list the user never saw cannot be chosen again, only downloaded again.
fn blame_download(error: ImportPuzzlesError) -> ImportPuzzlesError {
    match error {
        ImportPuzzlesError::DamagedSource(_)
        | ImportPuzzlesError::NoPuzzles(_)
        | ImportPuzzlesError::SourceNotFound(_)
        | ImportPuzzlesError::SourceUnreadable(_) => {
            ImportPuzzlesError::Download(RequestError::Malformed)
        }
        other => other,
    }
}
