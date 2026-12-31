//! The command table of the puzzle view: names, default keys and states.

use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use crate::assign_keys::{KeyCommand, NamedCommand};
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
    /// The key that starts it.
    pub key: KeyCommand,
    /// Whether the command currently applies.
    pub enabled: bool,
}

struct CommandSpec {
    id: CommandId,
    key: KeyCommand,
    name: fn(Language) -> &'static str,
}

const fn puzzle_key(slug: &'static str, keys: &'static str) -> KeyCommand {
    KeyCommand {
        area: "puzzles",
        slug,
        keys,
    }
}

const COMMAND_TABLE: [CommandSpec; 15] = [
    CommandSpec {
        id: CommandId::Next,
        key: puzzle_key("next", "N"),
        name: |language| tr!(language, "solve.command.next"),
    },
    CommandSpec {
        id: CommandId::Hint,
        key: puzzle_key("hint", "H"),
        name: |language| tr!(language, "solve.command.hint"),
    },
    CommandSpec {
        id: CommandId::ShowSolution,
        key: puzzle_key("show-solution", "S"),
        name: |language| tr!(language, "solve.command.solution"),
    },
    CommandSpec {
        id: CommandId::Replay,
        key: puzzle_key("replay", "R"),
        name: |language| tr!(language, "solve.command.replay"),
    },
    CommandSpec {
        id: CommandId::Analyse,
        key: puzzle_key("analyse", "A"),
        name: |language| tr!(language, "solve.command.analyse"),
    },
    CommandSpec {
        id: CommandId::StartOver,
        key: puzzle_key("start-over", ""),
        name: |language| tr!(language, "solve.command.start_over"),
    },
    CommandSpec {
        id: CommandId::ToggleFilter,
        key: puzzle_key("toggle-filter", "F"),
        name: |language| tr!(language, "solve.command.filter"),
    },
    CommandSpec {
        id: CommandId::ReplayBack,
        key: puzzle_key("replay-back", "Left"),
        name: |language| tr!(language, "solve.command.replay_back"),
    },
    CommandSpec {
        id: CommandId::ReplayForward,
        key: puzzle_key("replay-forward", "Right"),
        name: |language| tr!(language, "solve.command.replay_forward"),
    },
    CommandSpec {
        id: CommandId::ReplayStart,
        key: puzzle_key("replay-start", "Home"),
        name: |language| tr!(language, "solve.command.replay_start"),
    },
    CommandSpec {
        id: CommandId::ReplayEnd,
        key: puzzle_key("replay-end", "End"),
        name: |language| tr!(language, "solve.command.replay_end"),
    },
    CommandSpec {
        id: CommandId::ImportList,
        key: puzzle_key("import-list", ""),
        name: |language| tr!(language, "solve.command.import"),
    },
    CommandSpec {
        id: CommandId::OpenDatabase,
        key: puzzle_key("open-database", ""),
        name: |language| tr!(language, "solve.command.open_database"),
    },
    CommandSpec {
        id: CommandId::DismissError,
        key: puzzle_key("dismiss-error", ""),
        name: |language| tr!(language, "solve.command.dismiss"),
    },
    CommandSpec {
        id: CommandId::RetrySave,
        key: puzzle_key("retry-save", ""),
        name: |language| tr!(language, "solve.command.retry_save"),
    },
];

/// Builds the command list with enabled states for `snapshot`.
pub(crate) fn build_commands(
    snapshot: Option<&PuzzleSnapshot>,
    language: Language,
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

/// The key of a command, none for a command that is not in the table.
pub fn command_key(id: CommandId) -> KeyCommand {
    const NONE: KeyCommand = KeyCommand {
        area: "puzzles",
        slug: "other",
        keys: "",
    };
    COMMAND_TABLE
        .iter()
        .find(|spec| spec.id == id)
        .map_or(NONE, |spec| spec.key)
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
    match id {
        CommandId::Next => snapshot.can_next,
        CommandId::Hint => snapshot.can_hint,
        CommandId::ShowSolution => snapshot.can_reveal,
        CommandId::Replay => snapshot.can_replay,
        CommandId::Analyse => snapshot.can_analyse,
        CommandId::StartOver => snapshot.can_start_over,
        CommandId::ToggleFilter => snapshot.can_toggle_filter,
        CommandId::ReplayBack => snapshot.can_step_back,
        CommandId::ReplayForward => snapshot.can_step_forward,
        CommandId::ReplayStart => snapshot.can_step_start,
        CommandId::ReplayEnd => snapshot.can_step_end,
        CommandId::ImportList => snapshot.can_import_list,
        CommandId::OpenDatabase => snapshot.can_open_database,
        CommandId::DismissError => snapshot.can_dismiss_error,
        CommandId::RetrySave => snapshot.can_retry_save,
    }
}

/// The commands with a key, for the list of keys.
pub(crate) fn key_commands(language: Language) -> Vec<NamedCommand> {
    let commands = build_commands(None, language).into_iter();
    let named = commands.map(|entry| NamedCommand {
        name: entry.name,
        command: entry.key,
    });
    named
        .filter(|entry| !entry.command.keys.is_empty())
        .collect()
}
