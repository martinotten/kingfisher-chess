//! The command table of the game editor and its enabled states.

use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId};

use super::read_state::GameSnapshot;
use crate::translate_text::{Language, tr};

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

/// All commands in menu order.
pub(super) const COMMANDS: [CommandId; 20] = [
    CommandId::Previous,
    CommandId::Next,
    CommandId::PreviousVariation,
    CommandId::NextVariation,
    CommandId::Start,
    CommandId::End,
    CommandId::Flip,
    CommandId::Undo,
    CommandId::Redo,
    CommandId::Delete,
    CommandId::Comment,
    CommandId::Glyph1,
    CommandId::Glyph2,
    CommandId::Glyph3,
    CommandId::Glyph4,
    CommandId::Glyph5,
    CommandId::Glyph6,
    CommandId::Promote,
    CommandId::MakeMain,
    CommandId::OpenMenu,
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

/// The NAG a glyph command toggles.
pub(crate) fn glyph_for_command(id: CommandId) -> Option<Glyph> {
    match id {
        CommandId::Glyph1 => Some(Glyph(3)),
        CommandId::Glyph2 => Some(Glyph(1)),
        CommandId::Glyph3 => Some(Glyph(5)),
        CommandId::Glyph4 => Some(Glyph(6)),
        CommandId::Glyph5 => Some(Glyph(2)),
        CommandId::Glyph6 => Some(Glyph(4)),
        _ => None,
    }
}

/// The translated menu name of a command.
pub fn command_name(id: CommandId, language: Language) -> &'static str {
    match id {
        CommandId::Previous => tr!(language, "edit.command.previous"),
        CommandId::Next => tr!(language, "edit.command.next"),
        CommandId::PreviousVariation => tr!(language, "edit.command.previous_variation"),
        CommandId::NextVariation => tr!(language, "edit.command.next_variation"),
        CommandId::Start => tr!(language, "edit.command.start"),
        CommandId::End => tr!(language, "edit.command.end"),
        CommandId::Flip => tr!(language, "edit.command.flip"),
        CommandId::Undo => tr!(language, "edit.command.undo"),
        CommandId::Redo => tr!(language, "edit.command.redo"),
        CommandId::Delete => tr!(language, "edit.command.delete"),
        CommandId::Comment => tr!(language, "edit.command.comment"),
        CommandId::Glyph1 => tr!(language, "edit.command.glyph1"),
        CommandId::Glyph2 => tr!(language, "edit.command.glyph2"),
        CommandId::Glyph3 => tr!(language, "edit.command.glyph3"),
        CommandId::Glyph4 => tr!(language, "edit.command.glyph4"),
        CommandId::Glyph5 => tr!(language, "edit.command.glyph5"),
        CommandId::Glyph6 => tr!(language, "edit.command.glyph6"),
        CommandId::Promote => tr!(language, "edit.command.promote"),
        CommandId::MakeMain => tr!(language, "edit.command.make_main"),
        CommandId::OpenMenu => tr!(language, "edit.command.open_menu"),
    }
}

/// The default key label of a command.
pub fn command_key(id: CommandId) -> &'static str {
    match id {
        CommandId::Previous => "Left",
        CommandId::Next => "Right",
        CommandId::PreviousVariation => "Up",
        CommandId::NextVariation => "Down",
        CommandId::Start => "Home",
        CommandId::End => "End",
        CommandId::Flip => "F",
        CommandId::Undo => "Ctrl/Cmd+Z",
        CommandId::Redo => "Ctrl/Cmd+Shift+Z",
        CommandId::Delete => "Delete",
        CommandId::Comment => "C",
        CommandId::Glyph1 => "1",
        CommandId::Glyph2 => "2",
        CommandId::Glyph3 => "3",
        CommandId::Glyph4 => "4",
        CommandId::Glyph5 => "5",
        CommandId::Glyph6 => "6",
        CommandId::Promote => "",
        CommandId::MakeMain => "",
        CommandId::OpenMenu => "Shift+F10",
    }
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
pub(crate) fn command_enabled(
    id: CommandId,
    snapshot: Option<&GameSnapshot>,
    can_redo: bool,
) -> bool {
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
        CommandId::Start => has_previous,
        CommandId::End => has_children,
        CommandId::Flip | CommandId::Undo => true,
        CommandId::Redo => can_redo,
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
        CommandId::OpenMenu => true,
    }
}

/// Builds the command table for the current snapshot.
pub(super) fn build_commands(
    snapshot: Option<&GameSnapshot>,
    can_redo: bool,
    language: Language,
) -> Vec<Command> {
    COMMANDS
        .iter()
        .copied()
        .map(|id| Command {
            id,
            name: command_name(id, language),
            key: command_key(id),
            enabled: command_enabled(id, snapshot, can_redo),
        })
        .collect()
}
