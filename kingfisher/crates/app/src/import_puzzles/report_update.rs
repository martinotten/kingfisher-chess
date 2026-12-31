//! Updates delivered by an import job.

use super::describe_request::{ImportProgress, ImportSummary, InvalidLine, ListDownload};
use super::error::ImportPuzzlesError;

/// One value delivered by the import job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportUpdate {
    /// The list is still arriving.
    Downloading(ListDownload),
    /// Newest progress counters.
    Progress(ImportProgress),
    /// One invalid line and its place.
    InvalidLine(InvalidLine),
    /// The import ended with this result.
    Finished(Result<ImportSummary, ImportPuzzlesError>),
}
