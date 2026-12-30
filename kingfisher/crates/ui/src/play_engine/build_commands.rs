//! The command table of the play view with names, keys and enabled states.

use kingfisher_app::play_engine::{GameState, PlayScreen, PlaySnapshot};

use crate::translate_text::{Language, tr};

/// Identity of one command of the play view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Start the configured game.
    StartGame,
    /// Install an engine from the setup screen.
    InstallEngine,
    /// Flip the board.
    Flip,
    /// Take back the last move.
    TakeBack,
    /// Resign the game.
    Resign,
    /// Abort the game.
    Abort,
    /// Cancel the queued premove.
    CancelPremove,
    /// Open the finished game for analysis.
    Analyse,
    /// Start a rematch with the same settings.
    PlayAgain,
    /// Restart the failed engine.
    RestartEngine,
    /// End the game after an engine failure.
    EndGame,
}

/// One command with its translated name, default key and enabled state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Stable identity.
    pub id: CommandId,
    /// Translated visible name.
    pub name: &'static str,
    /// Default key, empty when unbound.
    pub key: &'static str,
    /// Whether the command currently applies.
    pub enabled: bool,
}

struct CommandSpec {
    id: CommandId,
    slug: &'static str,
    key: &'static str,
    name: fn(Language) -> &'static str,
}

const COMMAND_TABLE: [CommandSpec; 11] = [
    CommandSpec {
        id: CommandId::StartGame,
        slug: "start",
        key: "",
        name: |language| tr!(language, "play.command.start"),
    },
    CommandSpec {
        id: CommandId::InstallEngine,
        slug: "install-engine",
        key: "",
        name: |language| tr!(language, "play.command.install_engine"),
    },
    CommandSpec {
        id: CommandId::Flip,
        slug: "flip",
        key: "F",
        name: |language| tr!(language, "play.command.flip"),
    },
    CommandSpec {
        id: CommandId::TakeBack,
        slug: "takeback",
        key: "",
        name: |language| tr!(language, "play.command.takeback"),
    },
    CommandSpec {
        id: CommandId::Resign,
        slug: "resign",
        key: "",
        name: |language| tr!(language, "play.command.resign"),
    },
    CommandSpec {
        id: CommandId::Abort,
        slug: "abort",
        key: "",
        name: |language| tr!(language, "play.command.abort"),
    },
    CommandSpec {
        id: CommandId::CancelPremove,
        slug: "cancel-premove",
        key: "",
        name: |language| tr!(language, "play.command.cancel_premove"),
    },
    CommandSpec {
        id: CommandId::Analyse,
        slug: "analyse",
        key: "",
        name: |language| tr!(language, "play.command.analyse"),
    },
    CommandSpec {
        id: CommandId::PlayAgain,
        slug: "play-again",
        key: "",
        name: |language| tr!(language, "play.command.play_again"),
    },
    CommandSpec {
        id: CommandId::RestartEngine,
        slug: "restart-engine",
        key: "",
        name: |language| tr!(language, "play.command.restart_engine"),
    },
    CommandSpec {
        id: CommandId::EndGame,
        slug: "end-game",
        key: "",
        name: |language| tr!(language, "play.command.end_game"),
    },
];

fn command_spec(id: CommandId) -> Option<&'static CommandSpec> {
    COMMAND_TABLE.iter().find(|spec| spec.id == id)
}

/// The translated name of a play command.
pub fn command_name(id: CommandId, language: Language) -> &'static str {
    command_spec(id).map_or("", |spec| (spec.name)(language))
}

/// The default key label of a play command.
pub fn command_key(id: CommandId) -> &'static str {
    command_spec(id).map_or("", |spec| spec.key)
}

/// The stable slug used in element ids.
pub(crate) fn command_slug(id: CommandId) -> &'static str {
    command_spec(id).map_or("other", |spec| spec.slug)
}

fn game_of(snapshot: Option<&PlaySnapshot>) -> Option<&kingfisher_app::play_engine::GameSnapshot> {
    match snapshot?.screen {
        PlayScreen::Game(ref game) => Some(game),
        PlayScreen::Setup(_) => None,
    }
}

fn is_over(game: &kingfisher_app::play_engine::GameSnapshot) -> bool {
    matches!(game.state, GameState::Over(_))
}

fn is_paused(game: &kingfisher_app::play_engine::GameSnapshot) -> bool {
    matches!(
        game.state,
        GameState::EngineThinking {
            paused: Some(_),
            ..
        }
    )
}

/// Whether a command applies to the current snapshot.
pub(crate) fn command_enabled(id: CommandId, snapshot: Option<&PlaySnapshot>) -> bool {
    let game = game_of(snapshot);
    match id {
        CommandId::StartGame | CommandId::InstallEngine => {
            snapshot.is_some_and(|item| matches!(item.screen, PlayScreen::Setup(_)))
        }
        CommandId::Flip => game.is_some(),
        CommandId::TakeBack => game.is_some_and(|item| item.can_take_back),
        CommandId::Resign | CommandId::Abort => game.is_some_and(|item| item.resign_side.is_some()),
        CommandId::CancelPremove => game.is_some_and(|item| item.premove.is_some()),
        CommandId::Analyse | CommandId::PlayAgain => game.is_some_and(is_over),
        CommandId::RestartEngine | CommandId::EndGame => game.is_some_and(is_paused),
    }
}

/// Builds the command table for the current snapshot.
pub(super) fn build_commands(snapshot: Option<&PlaySnapshot>, language: Language) -> Vec<Command> {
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
