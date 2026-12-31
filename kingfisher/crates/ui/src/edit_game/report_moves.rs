//! Events the editor reports to the workspace and how sound cues are found.

use kingfisher_app::edit_game::NotationItem;
use kingfisher_domain::game_tree::{GameTree, NodeId, Step};

use super::GamePanel;
use super::capture_game::GameSnapshot;

/// Events the game view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditGameEvent {
    /// The selected node or its position changed.
    PositionChanged,
    /// The game content changed.
    ContentChanged,
    /// The visible side panel changed.
    PanelChanged(GamePanel),
    /// The user wants to play from the selected position.
    PlayFromHere,
    /// The user wants an engine review of the whole game.
    ReviewGame,
    /// The user wants to edit the shown position.
    SetUpPosition,
    /// A move was reached by playing or moving forward.
    MovePlayed {
        /// Standard algebraic notation of the destination move.
        san: String,
    },
}

/// Returns a move cue when `next` moved forward to a descendant move.
pub(super) fn played_event(previous: &GameSnapshot, next: &GameSnapshot) -> Option<EditGameEvent> {
    if previous.selected == next.selected
        || !is_descendant(previous.selected, next.selected, &next.tree)
    {
        return None;
    }
    let node = next.selected_node()?;
    if !matches!(node.step(), Some(Step::Move(_))) {
        return None;
    }
    let san = next.notation.iter().find_map(|item| match item {
        NotationItem::Move {
            node: item_node,
            san,
            ..
        } if *item_node == next.selected => Some(san.clone()),
        _ => None,
    })?;
    Some(EditGameEvent::MovePlayed { san })
}

fn is_descendant(ancestor: NodeId, node: NodeId, tree: &GameTree) -> bool {
    let mut current = node;
    while let Some(item) = tree.node(current) {
        if current == ancestor {
            return true;
        }
        let Some(parent) = item.parent() else {
            break;
        };
        current = parent;
    }
    false
}
