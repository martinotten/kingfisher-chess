//! The import port and its progress events.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::BoxFuture;

use super::describe_request::{ImportProgress, ImportSummary, InvalidLine, ListDownload};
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
    /// Puzzle CSV file, optionally compressed as `.zst`.
    pub source: &'a Path,
    /// File that receives the new puzzle database; it must not exist yet.
    pub target: &'a Path,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
    /// Receives progress and invalid-line events.
    pub on_event: &'a mut dyn FnMut(ImportEvent),
}

/// Blocking storage that turns a puzzle CSV into a database file.
pub trait ImportPuzzlesPort: Send + Sync {
    /// Imports `job.source` into `job.target`, reporting through the job.
    fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError>;
}

/// One download of the Lichess puzzle list.
pub struct ListJob {
    /// File that receives the compressed list; an older one is replaced.
    pub target: PathBuf,
    /// Cancellation signal.
    pub cancel: Cancel,
    /// Hears how much arrived.
    pub on_progress: Arc<dyn Fn(ListDownload) + Send + Sync>,
}

/// The server that publishes the puzzle list of Lichess.
pub trait PuzzleListPort: Send + Sync {
    /// Downloads the list. Nothing stays at the target when this fails.
    fn download(&self, job: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>>;

    /// Deletes a downloaded list that is no longer needed.
    fn discard(&self, list: &Path);
}
