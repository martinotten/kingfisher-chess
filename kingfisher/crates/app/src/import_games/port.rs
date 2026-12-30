//! The import port and its progress events.

use super::error::ImportGamesError;
use super::describe_request::{Damage, ImportProgress, ImportRequest, ImportSummary};
use crate::run_jobs::Cancel;

/// One event reported while an import runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportEvent {
    /// Newest progress counters.
    Progress(ImportProgress),
    /// One damaged game and its place in the source.
    Damaged(Damage),
}

/// A blocking import call with its progress listener.
pub struct ImportJob<'a> {
    /// What to import into which database.
    pub request: &'a ImportRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
    /// Receives progress and damage events.
    pub on_event: &'a mut dyn FnMut(ImportEvent),
}

/// Blocking storage that imports PGN sources into a database.
pub trait ImportGamesPort: Send + Sync {
    /// Imports every source in `job.request`, reporting through the job.
    fn import_games(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportGamesError>;
}
