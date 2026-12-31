//! Editing a starting position for a new game or for an open game.
//!
//! [`SetupPositionFlow`] owns the editable position, field drafts, validation
//! issues and the one-time confirmation before replacing a game with moves.
//! The composer applies a validated [`AppliedSetup`] with the normal
//! `ReplaceStart` edit or starts a new game from it.

mod describe_actions;
mod describe_fields;
mod describe_snapshot;
mod edit_position;
mod run_flow;

pub use describe_actions::{AppliedSetup, SetupAction, SetupEffects};
pub use describe_snapshot::{CastlingSlot, FenError, SetupIssue, SetupMode, SetupSnapshot};
pub use run_flow::SetupPositionFlow;

#[cfg(test)]
mod tests;
