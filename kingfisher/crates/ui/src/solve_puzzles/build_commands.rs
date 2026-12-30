//! The command table of the puzzle view: names, default keys and states.

use gpui::App;
use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use crate::translate_text::{Language, tr};

/// Identity of one command of the puzzle view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Fetch the next puzzle.
    Next,
    /// Advance the hint one step.
    Hint,
    /// Show the whole solution.
    ShowSolution,
    /// Restart the current puzzle.
    Replay,
    /// Open the puzzle position and solution as a game.
    Analyse,
    /// Start the session over from the beginning.
    StartOver,
    /// Reveal and focus the filter controls.
    ChangeFilter,
    /// Toggle the filter panel.
    ToggleFilter,
    /// Step one move back in the solution.
    ReplayBack,
    /// Step one move forward in the solution.
    ReplayForward,
    /// Go to the start of the solution.
    ReplayStart,
    /// Go to the end of the solution.
    ReplayEnd,
    /// Import a puzzle list.
    ImportList,
    /// Choose and open a puzzle database.
    OpenDatabase,
    /// Dismiss the action error.
    DismissError,
    /// Retry a failed session save.
    RetrySave,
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

struct CommandSpec {
    id: CommandId,
    key: &'static str,
    name: fn(Language) -> &'static str,
}

const COMMAND_TABLE: [CommandSpec; 16] = [
    CommandSpec {
        id: CommandId::Next,
        key: "N",
        name: |language| tr!(language, "solve.command.next"),
    },
    CommandSpec {
        id: CommandId::Hint,
        key: "H",
        name: |language| tr!(language, "solve.command.hint"),
    },
    CommandSpec {
        id: CommandId::ShowSolution,
        key: "S",
        name: |language| tr!(language, "solve.command.solution"),
    },
    CommandSpec {
        id: CommandId::Replay,
        key: "R",
        name: |language| tr!(language, "solve.command.replay"),
    },
    CommandSpec {
        id: CommandId::Analyse,
        key: "A",
        name: |language| tr!(language, "solve.command.analyse"),
    },
    CommandSpec {
        id: CommandId::StartOver,
        key: "",
        name: |language| tr!(language, "solve.command.start_over"),
    },
    CommandSpec {
        id: CommandId::ChangeFilter,
        key: "",
        name: |language| tr!(language, "solve.command.change_filter"),
    },
    CommandSpec {
        id: CommandId::ToggleFilter,
        key: "F",
        name: |language| tr!(language, "solve.command.filter"),
    },
    CommandSpec {
        id: CommandId::ReplayBack,
        key: "Left",
        name: |language| tr!(language, "solve.command.replay_back"),
    },
    CommandSpec {
        id: CommandId::ReplayForward,
        key: "Right",
        name: |language| tr!(language, "solve.command.replay_forward"),
    },
    CommandSpec {
        id: CommandId::ReplayStart,
        key: "Home",
        name: |language| tr!(language, "solve.command.replay_start"),
    },
    CommandSpec {
        id: CommandId::ReplayEnd,
        key: "End",
        name: |language| tr!(language, "solve.command.replay_end"),
    },
    CommandSpec {
        id: CommandId::ImportList,
        key: "",
        name: |language| tr!(language, "solve.command.import"),
    },
    CommandSpec {
        id: CommandId::OpenDatabase,
        key: "",
        name: |language| tr!(language, "solve.command.open_database"),
    },
    CommandSpec {
        id: CommandId::DismissError,
        key: "",
        name: |language| tr!(language, "solve.command.dismiss"),
    },
    CommandSpec {
        id: CommandId::RetrySave,
        key: "",
        name: |language| tr!(language, "solve.command.retry_save"),
    },
];

/// Builds the command list with enabled states for `snapshot`.
pub(crate) fn build_commands(
    snapshot: Option<&PuzzleSnapshot>,
    language: Language,
    _cx: &App,
) -> Vec<Command> {
    COMMAND_TABLE
        .iter()
        .map(|spec| Command {
            id: spec.id,
            name: (spec.name)(language),
            key: spec.key,
            enabled: command_enabled(spec.id, snapshot),
        })
        .collect()
}

/// Returns the default key text for a command.
pub fn command_key(id: CommandId) -> &'static str {
    COMMAND_TABLE
        .iter()
        .find(|spec| spec.id == id)
        .map_or("", |spec| spec.key)
}

/// Returns the translated name for a command.
pub fn command_name(id: CommandId, language: Language) -> &'static str {
    COMMAND_TABLE
        .iter()
        .find(|spec| spec.id == id)
        .map_or("", |spec| (spec.name)(language))
}

pub(crate) fn command_enabled(id: CommandId, snapshot: Option<&PuzzleSnapshot>) -> bool {
    let Some(snapshot) = snapshot else {
        return matches!(id, CommandId::ImportList | CommandId::OpenDatabase);
    };
    use kingfisher_app::solve_puzzles::{HintStep, PuzzleOutcome, PuzzleTabPhase};
    let solving = matches!(snapshot.phase, PuzzleTabPhase::Solving);
    let board = snapshot.board.as_ref();
    let solution_allowed = board.is_some_and(|board| {
        matches!(board.outcome, Some(PuzzleOutcome::Solved))
            || (matches!(board.outcome, Some(PuzzleOutcome::Failed))
                && board.hint == HintStep::Solution)
    });
    match id {
        CommandId::Next => solving && !snapshot.loading_next,
        CommandId::Hint => solving && board.is_some_and(|board| board.outcome.is_none()),
        CommandId::ShowSolution => {
            solving
                && board.is_some_and(|board| {
                    !matches!(board.outcome, Some(PuzzleOutcome::Solved))
                        && board.hint != HintStep::Solution
                })
        }
        CommandId::Replay | CommandId::Analyse => solving && board.is_some(),
        CommandId::StartOver | CommandId::ChangeFilter | CommandId::ToggleFilter => {
            snapshot.database.is_some()
        }
        CommandId::ReplayBack | CommandId::ReplayStart => solution_allowed,
        CommandId::ReplayForward => {
            solution_allowed
                && board.is_some_and(|board| {
                    board
                        .replaying
                        .is_some_and(|cursor| board.solution.len() > cursor)
                })
        }
        CommandId::ReplayEnd => {
            solution_allowed
                && board.is_some_and(|board| {
                    board
                        .replaying
                        .is_some_and(|cursor| cursor < board.solution.len())
                })
        }
        CommandId::ImportList => matches!(snapshot.phase, PuzzleTabPhase::NoDatabase),
        CommandId::OpenDatabase => matches!(snapshot.phase, PuzzleTabPhase::NoDatabase),
        CommandId::DismissError => snapshot.error.is_some(),
        CommandId::RetrySave => snapshot.can_retry_save,
    }
}
