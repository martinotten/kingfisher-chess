//! The explore position port.

use crate::run_jobs::Cancel;

use super::describe_request::{ExplorePositionRequest, PositionStats};
use super::error::ExplorePositionError;

/// One explore position job.
pub struct ExplorePositionJob<'a> {
    /// What to explore.
    pub request: &'a ExplorePositionRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
}

/// Storage port answering what was played after a position.
pub trait ExplorePositionPort: Send + Sync {
    /// Computes per-move statistics at one position under the filter.
    fn explore_position(
        &self,
        job: ExplorePositionJob<'_>,
    ) -> Result<PositionStats, ExplorePositionError>;
}
