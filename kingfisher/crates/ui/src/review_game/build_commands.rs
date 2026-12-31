//! The command table of the review view and its enabled states.

use kingfisher_app::review_game::{ReportFit, ReviewStatus};

use super::read_state::{ReviewGameState, start_ready};
use crate::assign_keys::KeyCommand;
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
    /// Choose engine and options for another review.
    NewReport,
    /// Leave the start form and show the report again.
    BackToReport,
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
    /// The key that starts it.
    pub key: KeyCommand,
    /// Whether the command currently applies.
    pub enabled: bool,
}

/// Builds the command list for the current view state.
pub(super) fn build_commands(
    state: Option<&ReviewGameState>,
    form_open: bool,
    has_error: bool,
    language: Language,
) -> Vec<Command> {
    let ended = state.is_some_and(|state| {
        !matches!(
            state.snapshot.status,
            ReviewStatus::Idle | ReviewStatus::Running
        )
    });
    vec![
        command(CommandId::Start, language, start_enabled(state)),
        command(CommandId::Cancel, language, running(state)),
        command(CommandId::Resume, language, can_resume(state)),
        command(CommandId::ApplyEdits, language, can_apply(state)),
        command(CommandId::NewReport, language, ended && !form_open),
        command(CommandId::BackToReport, language, ended && form_open),
        command(CommandId::InstallEngine, language, no_engines(state)),
        command(CommandId::DismissError, language, has_error),
    ]
}

fn command(id: CommandId, language: Language, enabled: bool) -> Command {
    Command {
        id,
        name: command_name(id, language),
        key: command_key(id),
        enabled,
    }
}

fn command_name(id: CommandId, language: Language) -> &'static str {
    match id {
        CommandId::Start => tr!(language, "review.command.start"),
        CommandId::Cancel => tr!(language, "review.command.cancel"),
        CommandId::NewReport => tr!(language, "review.command.new_report"),
        CommandId::BackToReport => tr!(language, "review.command.back"),
        CommandId::Resume => tr!(language, "review.command.resume"),
        CommandId::ApplyEdits => tr!(language, "review.command.apply"),
        CommandId::InstallEngine => tr!(language, "analysis.empty.install"),
        CommandId::DismissError => tr!(language, "common.dismiss"),
    }
}

/// The key of a command.
pub(super) fn command_key(id: CommandId) -> KeyCommand {
    let (area, slug, keys) = match id {
        // The game editor has the key, because the report may not be open yet.
        CommandId::Start => ("game", "review-game", "F12"),
        CommandId::Cancel => ("review", "cancel", "Escape"),
        CommandId::Resume
        | CommandId::NewReport
        | CommandId::BackToReport
        | CommandId::ApplyEdits
        | CommandId::InstallEngine
        | CommandId::DismissError => ("review", "other", ""),
    };
    KeyCommand { area, slug, keys }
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
            .is_some_and(|report| !report.edits.is_empty())
            && report_fit(state) == Some(ReportFit::Current)
    })
}

/// How the report relates to the game as it is now.
pub(super) fn report_fit(state: &ReviewGameState) -> Option<ReportFit> {
    state.snapshot.report_fit(state.game_revision)
}

fn no_engines(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| state.engines.is_empty())
}

fn start_enabled(state: Option<&ReviewGameState>) -> bool {
    state.is_some_and(|state| start_ready(state) && !running(Some(state)))
}
