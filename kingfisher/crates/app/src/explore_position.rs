//! Explore what was played after one chess position.

mod describe_request;
mod error;
mod port;
mod remember_database;
mod validate_request;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::query_position::PositionQuery;
use crate::run_jobs::Cancel;

pub use describe_request::{ExplorePositionRequest, MoveStats, PositionStats};
pub use error::ExplorePositionError;
pub use port::{ExplorePositionJob, ExplorePositionPort};
pub use remember_database::{DATABASE_KEY, load_database, save_database};

/// What the explorer knows about the position on the board.
pub type ExplorePositionState =
    PositionQuery<ExplorePositionRequest, PositionStats, ExplorePositionError>;

/// Explores positions in a database.
pub struct ExplorePositionFlow {
    port: Arc<dyn ExplorePositionPort>,
}

impl ExplorePositionFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn ExplorePositionPort>) -> Self {
        Self { port }
    }

    /// Checks the request and asks the database what was played here.
    ///
    /// # Errors
    ///
    /// Returns a validation or database error, including cancellation.
    pub fn explore(
        &self,
        request: &ExplorePositionRequest,
        cancel: &Cancel,
    ) -> Result<PositionStats, ExplorePositionError> {
        validate_request::validate_request(request)?;
        self.port
            .explore_position(ExplorePositionJob { request, cancel })
    }
}
