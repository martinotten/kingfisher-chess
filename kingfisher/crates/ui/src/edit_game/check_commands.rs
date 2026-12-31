//! Decides which commands the selected move allows.

use kingfisher_domain::game_tree::{GameTree, NodeId};

use super::CommandId;
use super::apply_shapes::node_shape_list;
use super::capture_game::GameSnapshot;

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
pub(super) fn command_enabled(id: CommandId, snapshot: Option<&GameSnapshot>) -> bool {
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
        CommandId::ClearShapes => tree
            .node(selected)
            .is_some_and(|node| !node_shape_list(node).is_empty()),
        CommandId::PreviousGame | CommandId::NextGame => snapshot.file_game.is_some(),
        CommandId::CopyPgn
        | CommandId::CopyFen
        | CommandId::SaveImage
        | CommandId::OpenMenu
        | CommandId::ShowMoves
        | CommandId::ShowExplorer
        | CommandId::ShowReport
        | CommandId::ShowInfo
        | CommandId::ReviewGame
        | CommandId::ToggleEvaluation
        | CommandId::ToggleEngines
        | CommandId::ToggleMoves => true,
    }
}
