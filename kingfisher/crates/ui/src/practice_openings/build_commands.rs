//! The command table of the opening practice view.

use kingfisher_app::practice_openings::{
    HintLevel, PracticeFeedback, PracticeSaveState, PracticeScreen, PracticeTraining,
    PracticeViewState,
};

use crate::assign_keys::KeyCommand;
use crate::translate_text::{Language, tr};

/// Identity of one command of the practice view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Start a session from the overview or result.
    Practice,
    /// Reveal the next hint level.
    RevealHint,
    /// Reveal the complete answer.
    ShowAnswer,
    /// Continue after feedback.
    Next,
    /// Return to the overview.
    BackToOverview,
    /// Retry a failed progress write.
    RetrySave,
    /// Choose another repertoire.
    ChooseRepertoire,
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

pub(super) fn build_commands(
    state: Option<&PracticeViewState>,
    language: Language,
) -> Vec<Command> {
    vec![
        command(CommandId::Practice, language, can_start(state)),
        command(CommandId::RevealHint, language, can_hint(state)),
        command(CommandId::ShowAnswer, language, can_show_answer(state)),
        command(CommandId::Next, language, can_next(state)),
        command(CommandId::BackToOverview, language, can_overview(state)),
        command(CommandId::RetrySave, language, can_retry_save(state)),
        command(CommandId::ChooseRepertoire, language, can_choose(state)),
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
        CommandId::Practice => tr!(language, "practice.command.practice"),
        CommandId::RevealHint => tr!(language, "practice.command.hint"),
        CommandId::ShowAnswer => tr!(language, "practice.command.show_answer"),
        CommandId::Next => tr!(language, "practice.command.next"),
        CommandId::BackToOverview => tr!(language, "practice.command.overview"),
        CommandId::RetrySave => tr!(language, "practice.command.retry_save"),
        CommandId::ChooseRepertoire => tr!(language, "practice.command.choose"),
    }
}

/// The key of a practice command.
pub(super) fn command_key(id: CommandId) -> KeyCommand {
    let (slug, keys) = match id {
        CommandId::Practice => ("practice", "P"),
        CommandId::RevealHint => ("hint", "H"),
        CommandId::ShowAnswer => ("show-answer", "S"),
        CommandId::Next => ("next", "N"),
        CommandId::BackToOverview => ("overview", "Escape"),
        CommandId::RetrySave => ("retry-save", ""),
        CommandId::ChooseRepertoire => ("choose", ""),
    };
    KeyCommand {
        area: "practice",
        slug,
        keys,
    }
}

fn can_start(state: Option<&PracticeViewState>) -> bool {
    state.is_some_and(|state| {
        matches!(
            state.screen,
            PracticeScreen::Overview | PracticeScreen::Result(_)
        ) && state.stats.has_cards_now()
    })
}

fn training(state: Option<&PracticeViewState>) -> Option<&PracticeTraining> {
    match state?.screen {
        PracticeScreen::Training(ref training) => Some(training),
        PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => None,
    }
}

fn can_hint(state: Option<&PracticeViewState>) -> bool {
    training(state).is_some_and(|training| {
        training.card.is_some()
            && training.feedback.is_none()
            && training.hint_level != Some(HintLevel::Three)
    })
}

fn can_show_answer(state: Option<&PracticeViewState>) -> bool {
    training(state).is_some_and(|training| {
        training.card.is_some()
            && (training.feedback.is_none() && training.hint_level != Some(HintLevel::Three)
                || matches!(
                    training.feedback,
                    Some(PracticeFeedback::Wrong { answer: None, .. })
                ))
    })
}

fn can_next(state: Option<&PracticeViewState>) -> bool {
    training(state).is_some_and(|training| training.feedback.is_some())
}

fn can_overview(state: Option<&PracticeViewState>) -> bool {
    state.is_some_and(|state| match state.screen {
        PracticeScreen::Training(_) | PracticeScreen::Result(_) => true,
        PracticeScreen::Overview | PracticeScreen::Loading(_) => false,
    })
}

fn can_retry_save(state: Option<&PracticeViewState>) -> bool {
    state.is_some_and(|state| matches!(state.save, PracticeSaveState::Failed(_)))
}

/// Answers that are not written yet would be lost with the repertoire.
fn can_choose(state: Option<&PracticeViewState>) -> bool {
    state.is_some_and(|state| {
        matches!(state.screen, PracticeScreen::Overview)
            && matches!(
                state.save,
                PracticeSaveState::Idle | PracticeSaveState::Saved
            )
    })
}
