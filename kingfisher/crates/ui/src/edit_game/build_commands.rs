//! The command table of the game editor and its enabled states.

use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId};

use super::capture_game::GameSnapshot;
use crate::translate_text::{Language, shortcut_text, tr};

/// Identity of one command of the game editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    /// Move to the previous move.
    Previous,
    /// Move to the next move.
    Next,
    /// Move to the previous sibling variation.
    PreviousVariation,
    /// Move to the next sibling variation.
    NextVariation,
    /// Go to the start of the line.
    Start,
    /// Go to the end of the main line below the selection.
    End,
    /// Go to the start of the current variation.
    VariationStart,
    /// Go to the end of the current variation.
    VariationEnd,
    /// Go to the previous branching point.
    PreviousBranchingPoint,
    /// Go to the next branching point.
    NextBranchingPoint,
    /// Flip the board.
    Flip,
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Delete the selected move and its continuation.
    Delete,
    /// Edit the comment of the selected move.
    Comment,
    /// Toggle the brilliant glyph.
    Glyph1,
    /// Toggle the good glyph.
    Glyph2,
    /// Toggle the interesting glyph.
    Glyph3,
    /// Toggle the dubious glyph.
    Glyph4,
    /// Toggle the mistake glyph.
    Glyph5,
    /// Toggle the blunder glyph.
    Glyph6,
    /// Promote the selected move among its siblings.
    Promote,
    /// Make the path to the selected move the main line.
    MakeMain,
    /// Open the move context menu.
    OpenMenu,
    /// Show the Moves side panel.
    ShowMoves,
    /// Show the Explorer side panel.
    ShowExplorer,
}

/// One command with its translated name, default key and enabled state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Stable identity.
    pub id: CommandId,
    /// Translated visible name.
    pub name: &'static str,
    /// Human-readable default key, empty when unbound.
    pub key: String,
    /// Whether the command currently applies.
    pub enabled: bool,
}

struct CommandSpec {
    id: CommandId,
    slug: &'static str,
    key: &'static str,
    glyph: Option<Glyph>,
    name: fn(Language) -> &'static str,
}

/// The one table of editor commands: name, default key, slug and glyph.
const COMMAND_TABLE: [CommandSpec; 26] = [
    CommandSpec {
        id: CommandId::Previous,
        slug: "previous",
        key: "Left",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous"),
    },
    CommandSpec {
        id: CommandId::Next,
        slug: "next",
        key: "Right",
        glyph: None,
        name: |language| tr!(language, "edit.command.next"),
    },
    CommandSpec {
        id: CommandId::PreviousVariation,
        slug: "previous-variation",
        key: "X",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_variation"),
    },
    CommandSpec {
        id: CommandId::NextVariation,
        slug: "next-variation",
        key: "C",
        glyph: None,
        name: |language| tr!(language, "edit.command.next_variation"),
    },
    CommandSpec {
        id: CommandId::Start,
        slug: "start",
        key: "Home, Shift+Up",
        glyph: None,
        name: |language| tr!(language, "edit.command.start"),
    },
    CommandSpec {
        id: CommandId::End,
        slug: "end",
        key: "End, Shift+Down",
        glyph: None,
        name: |language| tr!(language, "edit.command.end"),
    },
    CommandSpec {
        id: CommandId::VariationStart,
        slug: "variation-start",
        key: "Up",
        glyph: None,
        name: |language| tr!(language, "edit.command.variation_start"),
    },
    CommandSpec {
        id: CommandId::VariationEnd,
        slug: "variation-end",
        key: "Down",
        glyph: None,
        name: |language| tr!(language, "edit.command.variation_end"),
    },
    CommandSpec {
        id: CommandId::PreviousBranchingPoint,
        slug: "previous-branching",
        key: "Shift+Left",
        glyph: None,
        name: |language| tr!(language, "edit.command.previous_branching"),
    },
    CommandSpec {
        id: CommandId::NextBranchingPoint,
        slug: "next-branching",
        key: "Shift+Right",
        glyph: None,
        name: |language| tr!(language, "edit.command.next_branching"),
    },
    CommandSpec {
        id: CommandId::Flip,
        slug: "flip",
        key: "F",
        glyph: None,
        name: |language| tr!(language, "edit.command.flip"),
    },
    CommandSpec {
        id: CommandId::Undo,
        slug: "undo",
        key: "Z",
        glyph: None,
        name: |language| tr!(language, "edit.command.undo"),
    },
    CommandSpec {
        id: CommandId::Redo,
        slug: "redo",
        key: "Shift+Z",
        glyph: None,
        name: |language| tr!(language, "edit.command.redo"),
    },
    CommandSpec {
        id: CommandId::Delete,
        slug: "delete",
        key: "Delete",
        glyph: None,
        name: |language| tr!(language, "edit.command.delete"),
    },
    CommandSpec {
        id: CommandId::Comment,
        slug: "comment",
        key: "D",
        glyph: None,
        name: |language| tr!(language, "edit.command.comment"),
    },
    CommandSpec {
        id: CommandId::Glyph1,
        slug: "glyph1",
        key: "1",
        glyph: Some(Glyph(3)),
        name: |language| tr!(language, "edit.command.glyph1"),
    },
    CommandSpec {
        id: CommandId::Glyph2,
        slug: "glyph2",
        key: "2",
        glyph: Some(Glyph(1)),
        name: |language| tr!(language, "edit.command.glyph2"),
    },
    CommandSpec {
        id: CommandId::Glyph3,
        slug: "glyph3",
        key: "3",
        glyph: Some(Glyph(5)),
        name: |language| tr!(language, "edit.command.glyph3"),
    },
    CommandSpec {
        id: CommandId::Glyph4,
        slug: "glyph4",
        key: "4",
        glyph: Some(Glyph(6)),
        name: |language| tr!(language, "edit.command.glyph4"),
    },
    CommandSpec {
        id: CommandId::Glyph5,
        slug: "glyph5",
        key: "5",
        glyph: Some(Glyph(2)),
        name: |language| tr!(language, "edit.command.glyph5"),
    },
    CommandSpec {
        id: CommandId::Glyph6,
        slug: "glyph6",
        key: "6",
        glyph: Some(Glyph(4)),
        name: |language| tr!(language, "edit.command.glyph6"),
    },
    CommandSpec {
        id: CommandId::Promote,
        slug: "promote",
        key: "",
        glyph: None,
        name: |language| tr!(language, "edit.command.promote"),
    },
    CommandSpec {
        id: CommandId::MakeMain,
        slug: "make-main",
        key: "",
        glyph: None,
        name: |language| tr!(language, "edit.command.make_main"),
    },
    CommandSpec {
        id: CommandId::OpenMenu,
        slug: "open-menu",
        key: "Shift+F10",
        glyph: None,
        name: |language| tr!(language, "edit.command.open_menu"),
    },
    CommandSpec {
        id: CommandId::ShowMoves,
        slug: "show-moves",
        key: "a",
        glyph: None,
        name: |language| tr!(language, "edit.command.show_moves"),
    },
    CommandSpec {
        id: CommandId::ShowExplorer,
        slug: "show-explorer",
        key: "b",
        glyph: None,
        name: |language| tr!(language, "edit.command.show_explorer"),
    },
];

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

/// The default key label of a command for the platform and language.
pub fn command_key(id: CommandId, language: Language, is_mac: bool) -> String {
    let key = command_spec(id).map_or("", |spec| spec.key);
    if matches!(id, CommandId::Undo | CommandId::Redo) {
        shortcut_text(language, is_mac, key)
    } else {
        key.to_owned()
    }
}

/// The stable slug used in element ids.
pub(super) fn command_slug(id: CommandId) -> &'static str {
    command_spec(id).map_or("other", |spec| spec.slug)
}

fn selected_node(tree: &GameTree, snapshot: &GameSnapshot) -> Option<NodeId> {
    (!snapshot.at_root())
        .then_some(snapshot.selected)
        .filter(|id| tree.node(*id).is_some())
}

fn has_sibling_variation(tree: &GameTree, snapshot: &GameSnapshot) -> bool {
    let Some(node) = tree.node(snapshot.selected) else {
        return false;
    };
    node.parent()
        .and_then(|parent| tree.children(parent))
        .is_some_and(|children| children.len() > 1)
}

fn on_main_line(tree: &GameTree, mut node: NodeId) -> bool {
    loop {
        let Some(parent_id) = tree.node(node).and_then(|item| item.parent()) else {
            return true;
        };
        let first = tree
            .children(parent_id)
            .and_then(|children| children.first().copied());
        if first != Some(node) {
            return false;
        }
        node = parent_id;
    }
}

fn can_promote(tree: &GameTree, snapshot: &GameSnapshot) -> bool {
    selected_node(tree, snapshot).is_some()
        && !on_main_line(tree, snapshot.selected)
        && tree
            .node(snapshot.selected)
            .and_then(|node| node.parent())
            .is_some()
}

fn can_make_main(tree: &GameTree, snapshot: &GameSnapshot) -> bool {
    selected_node(tree, snapshot).is_some() && !on_main_line(tree, snapshot.selected)
}

/// Whether a command applies to the current snapshot.
pub(crate) fn command_enabled(id: CommandId, snapshot: Option<&GameSnapshot>) -> bool {
    let Some(snapshot) = snapshot else {
        return false;
    };
    let tree = &snapshot.tree;
    let selected = snapshot.selected;
    let has_children = tree
        .children(selected)
        .is_some_and(|children| !children.is_empty());
    let has_previous = tree.node(selected).and_then(|node| node.parent()).is_some();
    match id {
        CommandId::Previous => has_previous,
        CommandId::Next => has_children,
        CommandId::PreviousVariation | CommandId::NextVariation => {
            has_sibling_variation(tree, snapshot)
        }
        CommandId::Start | CommandId::VariationStart => has_previous,
        CommandId::End | CommandId::VariationEnd => has_children,
        CommandId::PreviousBranchingPoint => has_previous,
        CommandId::NextBranchingPoint => has_children,
        CommandId::Flip => true,
        CommandId::Undo => snapshot.can_undo,
        CommandId::Redo => snapshot.can_redo,
        CommandId::Delete
        | CommandId::Comment
        | CommandId::Glyph1
        | CommandId::Glyph2
        | CommandId::Glyph3
        | CommandId::Glyph4
        | CommandId::Glyph5
        | CommandId::Glyph6 => selected_node(tree, snapshot).is_some(),
        CommandId::Promote => can_promote(tree, snapshot),
        CommandId::MakeMain => can_make_main(tree, snapshot),
        CommandId::OpenMenu | CommandId::ShowMoves | CommandId::ShowExplorer => true,
    }
}

/// Builds the command table for the current snapshot.
pub(super) fn build_commands(
    snapshot: Option<&GameSnapshot>,
    language: Language,
    is_mac: bool,
) -> Vec<Command> {
    COMMAND_TABLE
        .iter()
        .map(|spec| Command {
            id: spec.id,
            name: (spec.name)(language),
            key: command_key(spec.id, language, is_mac),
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
    fn command_keys_follow_platform_and_language() {
        assert_eq!(command_key(CommandId::Flip, Language::English, false), "F");
        assert_eq!(
            command_key(CommandId::Previous, Language::English, false),
            "Left"
        );
        assert_eq!(
            command_key(CommandId::OpenMenu, Language::English, false),
            "Shift+F10"
        );
        assert_eq!(
            command_key(CommandId::Undo, Language::English, false),
            "Ctrl+Z"
        );
        assert_eq!(
            command_key(CommandId::Undo, Language::English, true),
            "Cmd+Z"
        );
        assert_eq!(
            command_key(CommandId::Redo, Language::German, false),
            "Strg+Shift+Z"
        );
        assert_eq!(
            command_key(CommandId::Redo, Language::German, true),
            "Cmd+Shift+Z"
        );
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
