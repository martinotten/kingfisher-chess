//! The import port and its progress events.

use super::describe_request::{ImportProgress, ImportRequest, ImportSummary, InvalidLine};
use super::error::ImportPuzzlesError;
use crate::run_jobs::Cancel;

/// One event reported while an import runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportEvent {
    /// Newest progress counters.
    Progress(ImportProgress),
    /// One invalid line and its place in the source.
    InvalidLine(InvalidLine),
}

/// A blocking import call with its progress listener.
pub struct ImportJob<'a> {
    /// What to import where.
    pub request: &'a ImportRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
    /// Receives progress and invalid-line events.
    pub on_event: &'a mut dyn FnMut(ImportEvent),
}

/// Blocking storage that turns a puzzle CSV into a database file.
pub trait ImportPuzzlesPort: Send + Sync {
    /// Imports the source in `job.request`, reporting through the job.
    fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError>;
}
