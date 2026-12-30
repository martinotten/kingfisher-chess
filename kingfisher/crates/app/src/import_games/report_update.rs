//! Updates delivered by an import job.

use super::describe_request::{Damage, ImportProgress, ImportSummary};
use super::error::ImportGamesError;

/// One value delivered by the import job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportUpdate {
    /// Newest progress counters.
    Progress(ImportProgress),
    /// One damaged game and its place.
    Damaged(Damage),
    /// The import ended with this result.
    Finished(Result<ImportSummary, ImportGamesError>),
}
