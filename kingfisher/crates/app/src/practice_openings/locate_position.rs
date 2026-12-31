//! Finding a repertoire position again in the games of its file.

use kingfisher_domain::compare_position::PositionKey;
use kingfisher_domain::game_tree::{GameTree, NodeId};

use crate::locate_game::{OpenedFile, OpenedGame};

/// The first game of `file` that reaches `position`.
///
/// Games that cannot be read are passed over; opening them reports the reason.
pub fn game_with_position(file: &OpenedFile, position: &PositionKey) -> Option<OpenedGame> {
    (0..file.len())
        .filter_map(|index| file.open_game(index).ok())
        .find(|game| node_with_position(&game.tree, position).is_some())
}

/// The first move of `tree` that reaches `position`.
pub fn node_with_position(tree: &GameTree, position: &PositionKey) -> Option<NodeId> {
    let reaches = |id: &NodeId| {
        tree.node(*id)
            .is_some_and(|node| &PositionKey::of(node.position()) == position)
    };
    if reaches(&tree.root()) {
        return Some(tree.root());
    }
    tree.descendants(tree.root())?.into_iter().find(reaches)
}
