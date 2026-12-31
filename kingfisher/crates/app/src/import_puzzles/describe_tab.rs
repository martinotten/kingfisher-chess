//! Tab value, actions, effects and immutable snapshots for importing puzzles.

use std::path::PathBuf;
use std::sync::Arc;

use super::describe_request::{
    ImportProgress, ImportRequest, ImportSummary, InvalidLine, ListDownload, PuzzleSource,
};
use super::error::ImportPuzzlesError;
use super::report_update::ImportUpdate;

/// Number of invalid lines kept in the snapshot list.
pub const INVALID_LINE_LIMIT: usize = 100;

/// One user or job action applied to the import tab.
pub enum ImportAction {
    /// Start importing one source into one target.
    Start(ImportRequest),
    /// Feed one update from the numbered import job.
    Update {
        /// Job number that produced the update.
        job: u64,
        /// Progress, invalid line or finish.
        update: ImportUpdate,
    },
    /// Cancel the running import.
    Cancel,
    /// Clear the finished import and return to an empty form.
    Reset,
}

/// Work the owner must run outside the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportEffect {
    /// Run the import job with this number and feed its updates back.
    Start {
        /// Job number of the run.
        job: u64,
        /// Source and target paths.
        request: ImportRequest,
    },
    /// Open the newly imported database in the puzzle solving flow.
    OpenDatabase(PathBuf),
}

/// Where an import currently is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportTabPhase {
    /// No import has started yet.
    Idle,
    /// An import job is running.
    Importing,
    /// The user cancelled the running import.
    Cancelled,
    /// The import finished and wrote the target database.
    Succeeded(ImportSummary),
    /// The import failed with this error.
    Failed(ImportPuzzlesError),
}

/// Immutable view state shared as one `Arc` per render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSnapshot {
    /// Number of the current or last job.
    pub job: u64,
    /// Current phase.
    pub phase: ImportTabPhase,
    /// Source of the current import.
    pub source: Option<PuzzleSource>,
    /// Target database of the current import.
    pub target: Option<PathBuf>,
    /// The download of the list while it still runs.
    pub download: Option<ListDownload>,
    /// Latest counters.
    pub progress: ImportProgress,
    /// Invalid lines seen so far, in arrival order.
    pub invalid_lines: Arc<Vec<InvalidLine>>,
}

impl Default for ImportSnapshot {
    fn default() -> Self {
        Self {
            job: 0,
            phase: ImportTabPhase::Idle,
            source: None,
            target: None,
            download: None,
            progress: ImportProgress::default(),
            invalid_lines: Arc::new(Vec::new()),
        }
    }
}
