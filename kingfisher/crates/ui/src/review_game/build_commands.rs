//! The command table of the review view and its enabled states.

use kingfisher_app::review_game::ReviewStatus;

use super::read_state::{ReviewGameState, start_ready};
use crate::translate_text::{Language, tr};

/// Identity of one command of the review view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Start a review or start a fresh one after a result.
    Start,
    /// Cancel the running review.
    Cancel,
    /// Continue a stopped review.
    Resume,
    /// Apply the report edits to the game.
    ApplyEdits,
    /// Open the engine installation flow.
    InstallEngine,
    /// Dismiss the last action error.
    DismissError,
}

/// One command with its translated name, default key and enabled state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Stable identity.
    pub id: CommandId,
    /// Translated visible name.
    pub name: &'static str,
    /// Human-readable default key, empty when unbound.
    pub key: &'static str,
    /// Whether the command currently applies.
    pub enabled: bool,
}

/// Builds the command list for the current view state.
pub(super) fn build_commands(
    state: Option<&ReviewGameState>,
    applied: bool,
    has_error: bool,
    language: Language,
) -> Vec<Command> {
    vec![
        command(CommandId::Start, language, state, start_enabled(state)),
        command(CommandId::Cancel, language, state, running(state)),
        command(CommandId::Resume, language, state, can_resume(state)),
        command(
            CommandId::ApplyEdits,
            language,
            state,
            can_apply(state) && !applied,
        ),
        command(CommandId::InstallEngine, language, state, no_engines(state)),
        command(CommandId::DismissError, language, state, has_error),
    ]
}

fn command(
    id: CommandId,
    language: Language,
    state: Option<&ReviewGameState>,
    enabled: bool,
) -> Command {
    Command {
        id,
        name: command_name(id, language, state),
        key: command_key(id),
        enabled,
    }
}

fn command_name(
    id: CommandId,
    language: Language,
    state: Option<&ReviewGameState>,
) -> &'static str {
    match id {
        CommandId::Start
            if state.is_some_and(|state| state.snapshot.status == ReviewStatus::Finished) =>
        {
            tr!(language, "review.command.new_report")
        }
        CommandId::Start => tr!(language, "review.command.start"),
        CommandId::Cancel => tr!(language, "review.command.cancel"),
        CommandId::Resume => tr!(language, "review.command.resume"),
        CommandId::ApplyEdits => tr!(language, "review.command.apply"),
        CommandId::InstallEngine => tr!(language, "analysis.empty.install"),
        CommandId::DismissError => tr!(language, "common.dismiss"),
    }
}

/// The default key of a command in the old app.
pub(super) fn command_key(id: CommandId) -> &'static str {
    match id {
        CommandId::Start => "F12",
        CommandId::Cancel => "Escape",
        CommandId::Resume
        | CommandId::ApplyEdits
        | CommandId::InstallEngine
        | CommandId::DismissError => "",
    }
}

fn running(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| state.snapshot.status == ReviewStatus::Running)
}

fn can_resume(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| state.snapshot.can_continue() && start_ready(state))
}

fn can_apply(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| {
        state
            .snapshot
            .report
            .as_ref()
            .is_some_and(|report| !report.edits().is_empty())
    })
}

fn no_engines(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| state.engines.is_empty())
}

fn start_enabled(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| start_ready(state) && !running(Some(state)))
}
