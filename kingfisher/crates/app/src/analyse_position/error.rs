//! Failures returned by the analysis façade before a command is queued.

use thiserror::Error;

use super::publish_analysis::EngineId;

/// Why an analysis operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum AnalyseError {
    /// The engine identifier is not part of this tab's analysis.
    #[error("engine {0} is not part of this tab")]
    UnknownEngine(EngineId),
    /// The same engine identifier was supplied twice.
    #[error("engine {0} is listed more than once")]
    DuplicateEngine(EngineId),
    /// The move path is not legal from its start position.
    #[error("the moves are not legal from the start position")]
    IllegalMove,
}
