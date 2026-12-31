//! The commands of the game editor with their names, keys and enabled states.

use kingfisher_domain::game_tree::Glyph;

use super::capture_game::GameSnapshot;
use super::check_commands::command_enabled;
use super::list_commands::{COMMAND_TABLE, CommandId, CommandSpec};
use crate::assign_keys::KeyCommand;
use crate::translate_text::Language;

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

/// The six glyph commands in key order.
pub const GLYPH_COMMANDS: [CommandId; 6] = [
    CommandId::Glyph1,
    CommandId::Glyph2,
    CommandId::Glyph3,
    CommandId::Glyph4,
    CommandId::Glyph5,
    CommandId::Glyph6,
];

fn command_spec(id: CommandId) -> Option<&'static CommandSpec> {
    COMMAND_TABLE.iter().find(|spec| spec.id == id)
}

/// The NAG a glyph command toggles.
pub(crate) fn glyph_for_command(id: CommandId) -> Option<Glyph> {
    command_spec(id).and_then(|spec| spec.glyph)
}

/// The translated menu name of a command.
pub fn command_name(id: CommandId, language: Language) -> &'static str {
    command_spec(id).map_or("", |spec| (spec.name)(language))
}

/// The key of a command, none for a command that is not in the table.
pub fn command_key(id: CommandId) -> KeyCommand {
    const NONE: KeyCommand = KeyCommand {
        area: "game",
        slug: "other",
        keys: "",
    };
    command_spec(id).map_or(NONE, |spec| spec.key)
}

/// The stable slug used in element ids.
pub(super) fn command_slug(id: CommandId) -> &'static str {
    command_key(id).slug
}

/// Builds the command table for the current snapshot.
pub(super) fn build_commands(snapshot: Option<&GameSnapshot>, language: Language) -> Vec<Command> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use kingfisher_app::edit_game::EditedGame;
    use kingfisher_domain::parse_pgn::parse_game;

    fn snapshot(pgn: &str, path: &[usize]) -> GameSnapshot {
        let mut game = EditedGame::from_tree(parse_game(pgn).tree);
        game.go_to_path(path);
        GameSnapshot::capture(&game)
    }

    #[test]
    fn command_states_cover_missing_selection_and_variations() {
        for id in [CommandId::Flip, CommandId::Previous, CommandId::Delete] {
            assert!(!command_enabled(id, None));
        }
        let mut game = EditedGame::from_tree(parse_game("1. e4 *").tree);
        let root = game.tree().root();
        let child = game
            .tree()
            .children(root)
            .and_then(|items| items.first().copied())
            .expect("child");
        game.delete(child).expect("delete");
        let mut detached = GameSnapshot::capture(&game);
        detached.selected = child;
        assert_eq!(detached.selected, child);
        assert!(!command_enabled(
            CommandId::PreviousVariation,
            Some(&detached)
        ));
        assert!(!command_enabled(CommandId::Promote, Some(&detached)));
        let variation = snapshot("1. e4 e5 (1... c5 2. Nf3) *", &[0, 1, 0]);
        assert!(command_enabled(CommandId::Promote, Some(&variation)));
        assert!(command_enabled(CommandId::MakeMain, Some(&variation)));
        let mainline = snapshot("1. e4 e5 *", &[0, 0]);
        assert!(!command_enabled(CommandId::MakeMain, Some(&mainline)));
    }

    #[test]
    fn command_states_reject_single_variations_and_promote_mainline_and_root() {
        let single = snapshot("1. e4 *", &[0]);
        assert!(!command_enabled(
            CommandId::PreviousVariation,
            Some(&single)
        ));
        assert!(!command_enabled(CommandId::NextVariation, Some(&single)));
        let root = snapshot("1. e4 *", &[]);
        assert!(!command_enabled(CommandId::Promote, Some(&root)));
        let mainline = snapshot("1. e4 e5 *", &[0, 0]);
        assert!(!command_enabled(CommandId::Promote, Some(&mainline)));
        let variation = snapshot("1. e4 e5 (1... c5 2. Nf3) *", &[0, 1, 0]);
        assert!(command_enabled(CommandId::Promote, Some(&variation)));
    }
}
