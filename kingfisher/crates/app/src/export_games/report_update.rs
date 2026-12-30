//! Updates delivered by an export job.

use super::describe_request::{ExportProgress, ExportSummary};
use super::error::ExportGamesError;

/// One value delivered by the export job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportUpdate {
    /// Newest progress counters.
    Progress(ExportProgress),
    /// The export ended with this result.
    Finished(Result<ExportSummary, ExportGamesError>),
}
