//! DuckDB-backed exploration of what was played after a position.

mod check_games;
mod collect_stats;
mod run_explore;
mod scan_start;
mod search_database;

#[cfg(test)]
mod tests;

use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionJob, ExplorePositionPort, PositionStats,
};

/// DuckDB implementation of the explore position port.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbExplorer;

impl DuckDbExplorer {
    /// Creates an explorer.
    pub fn new() -> Self {
        Self
    }
}

impl ExplorePositionPort for DuckDbExplorer {
    fn explore_position(
        &self,
        job: ExplorePositionJob<'_>,
    ) -> Result<PositionStats, ExplorePositionError> {
        run_explore::run_explore(&job)
    }
}
