//! Failures of a game review and of applying its report.

use kingfisher_domain::edit_tree::EditError;

use crate::run_engine::EngineError;

/// Why a review failed while it was running.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReviewFailure {
    /// The engine could not be started, configured or searched.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// The engine answered without a usable legal first line.
    #[error("the engine returned no usable evaluation")]
    InvalidEvaluation,
    /// The background work stopped without a result.
    #[error("the review job stopped unexpectedly")]
    JobFailed,
}

/// Why a review operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReviewError {
    /// The requested engine binary path is empty.
    #[error("the review engine path is empty")]
    EmptyEngine,
    /// An engine option is empty or contains a line break.
    #[error("engine option {name} is invalid")]
    InvalidOption {
        /// Name of the rejected option.
        name: String,
    },
    /// The search limit is zero or otherwise invalid.
    #[error("the review search limit must be positive")]
    InvalidLimit,
    /// The snapshot's main line is not a consistent sequence of moves.
    #[error("the game tree main line is inconsistent")]
    InvalidTree,
    /// There is no finished report to apply.
    #[error("there is no finished report")]
    NoReport,
    /// The game changed after the snapshot the report belongs to.
    #[error("the game has changed since the report was started")]
    GameChanged,
    /// There is no failed or cancelled review with missing positions.
    #[error("there is no unfinished review to continue")]
    NothingToContinue,
    /// Applying the report's edits failed.
    #[error(transparent)]
    Edit(#[from] EditError),
}
