//! The command table of the play view with names, keys and enabled states.

use kingfisher_app::play_engine::{GameState, PlayScreen, PlaySnapshot};

use crate::assign_keys::{KeyCommand, NamedCommand};
use crate::translate_text::{Language, tr};

/// Identity of one command of the play view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Start the configured game.
    StartGame,
    /// Cancel the running start job.
    CancelStart,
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
    /// Offer a draw to the other person.
    OfferDraw,
    /// Accept the pending draw offer.
    AcceptDraw,
    /// Claim a threefold or fifty-move draw.
    ClaimDraw,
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

const fn play_key(slug: &'static str, keys: &'static str) -> KeyCommand {
    KeyCommand {
        area: "play",
        slug,
        keys,
    }
}

const COMMAND_TABLE: [CommandSpec; 15] = [
    CommandSpec {
        id: CommandId::StartGame,
        key: play_key("start", ""),
        name: |language| tr!(language, "play.command.start"),
    },
    CommandSpec {
        id: CommandId::CancelStart,
        key: play_key("cancel-start", ""),
        name: |language| tr!(language, "play.command.cancel_start"),
    },
    CommandSpec {
        id: CommandId::InstallEngine,
        key: play_key("install-engine", ""),
        name: |language| tr!(language, "play.command.install_engine"),
    },
    CommandSpec {
        id: CommandId::Flip,
        key: play_key("flip", "F"),
        name: |language| tr!(language, "play.command.flip"),
    },
    CommandSpec {
        id: CommandId::TakeBack,
        key: play_key("takeback", ""),
        name: |language| tr!(language, "play.command.takeback"),
    },
    CommandSpec {
        id: CommandId::Resign,
        key: play_key("resign", ""),
        name: |language| tr!(language, "play.command.resign"),
    },
    CommandSpec {
        id: CommandId::Abort,
        key: play_key("abort", ""),
        name: |language| tr!(language, "play.command.abort"),
    },
    CommandSpec {
        id: CommandId::OfferDraw,
        key: play_key("offer-draw", ""),
        name: |language| tr!(language, "play.command.draw"),
    },
    CommandSpec {
        id: CommandId::AcceptDraw,
        key: play_key("accept-draw", ""),
        name: |language| tr!(language, "play.command.accept_draw"),
    },
    CommandSpec {
        id: CommandId::ClaimDraw,
        key: play_key("claim-draw", ""),
        name: |language| tr!(language, "play.command.claim_draw"),
    },
    CommandSpec {
        id: CommandId::CancelPremove,
        key: play_key("cancel-premove", "Escape"),
        name: |language| tr!(language, "play.command.cancel_premove"),
    },
    CommandSpec {
        id: CommandId::Analyse,
        key: play_key("analyse", ""),
        name: |language| tr!(language, "play.command.analyse"),
    },
    CommandSpec {
        id: CommandId::PlayAgain,
        key: play_key("play-again", ""),
        name: |language| tr!(language, "play.command.play_again"),
    },
    CommandSpec {
        id: CommandId::RestartEngine,
        key: play_key("restart-engine", ""),
        name: |language| tr!(language, "play.command.restart_engine"),
    },
    CommandSpec {
        id: CommandId::EndGame,
        key: play_key("end-game", ""),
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

/// The key of a play command, none for a command that is not in the table.
pub fn command_key(id: CommandId) -> KeyCommand {
    const NONE: KeyCommand = KeyCommand {
        area: "play",
        slug: "other",
        keys: "",
    };
    command_spec(id).map_or(NONE, |spec| spec.key)
}

/// The stable slug used in element ids.
pub(crate) fn command_slug(id: CommandId) -> &'static str {
    command_key(id).slug
}

fn game_of(snapshot: Option<&PlaySnapshot>) -> Option<&kingfisher_app::play_engine::GameSnapshot> {
    match snapshot?.screen {
        PlayScreen::Game(ref game) => Some(game),
        PlayScreen::Setup(_) | PlayScreen::Starting => None,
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
        CommandId::CancelStart => {
            snapshot.is_some_and(|item| matches!(item.screen, PlayScreen::Starting))
        }
        CommandId::Flip => game.is_some(),
        CommandId::TakeBack => game.is_some_and(|item| item.can_take_back),
        CommandId::Resign | CommandId::Abort => game.is_some_and(|item| item.resign_side.is_some()),
        CommandId::OfferDraw => game.is_some_and(|item| item.can_offer_draw),
        CommandId::AcceptDraw => game.is_some_and(|item| item.draw_offer.is_some()),
        CommandId::ClaimDraw => game.is_some_and(|item| item.claimable_draw.is_some()),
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

/// The commands of a running game, for the list of keys.
pub(crate) fn key_commands(language: Language) -> Vec<NamedCommand> {
    use self::CommandId::{Abort, CancelPremove, ClaimDraw, Flip, OfferDraw, Resign, TakeBack};
    let commands = [
        Flip,
        TakeBack,
        OfferDraw,
        ClaimDraw,
        Resign,
        Abort,
        CancelPremove,
    ];
    let named = commands.map(|id| NamedCommand {
        name: command_name(id, language),
        command: command_key(id),
    });
    Vec::from(named)
}
