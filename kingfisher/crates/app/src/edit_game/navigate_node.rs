//! Moving the selection through the tree without changing its content.

use kingfisher_domain::edit_tree::Editor;
use kingfisher_domain::game_tree::NodeId;

/// Selects the root of the game, or the repertoire start when a valid
/// `Start` tag names a node path.
pub(super) fn go_to_start(editor: &mut Editor) -> NodeId {
    if let Some(path) = start_tag_path(editor) {
        return go_to_path(editor, &path);
    }
    let root = editor.tree().root();
    editor.select(root);
    root
}

fn start_tag_path(editor: &Editor) -> Option<Vec<usize>> {
    let value = editor
        .tree()
        .tags()
        .iter()
        .find(|tag| tag.name.eq_ignore_ascii_case("Start"))
        .map(|tag| tag.value.as_str())?;
    serde_json::from_str::<Vec<usize>>(value).ok()
}

/// Selects the end of the main line below the selected node.
pub(super) fn go_to_end(editor: &mut Editor) -> NodeId {
    let mut node = editor.selected();
    while let Some(child) = editor
        .tree()
        .children(node)
        .and_then(|children| children.first().copied())
    {
        node = child;
    }
    editor.select(node);
    node
}

/// Selects the next sibling variation, wrapping around.
pub(super) fn next_variation(editor: &mut Editor) -> bool {
    step_variation(editor, 1)
}

/// Selects the previous sibling variation, wrapping around.
pub(super) fn previous_variation(editor: &mut Editor) -> bool {
    step_variation(editor, -1)
}

fn step_variation(editor: &mut Editor, offset: isize) -> bool {
    let selected = editor.selected();
    let target = {
        let tree = editor.tree();
        tree.node(selected)
            .and_then(|node| node.parent())
            .and_then(|parent| {
                let children = tree.children(parent)?;
                let count = children.len();
                if count <= 1 {
                    return None;
                }
                let position = children.iter().position(|child| *child == selected)?;
                let next = (position as isize + offset).rem_euclid(count as isize) as usize;
                children.get(next).copied()
            })
    };
    target.is_some_and(|child| editor.select(child))
}

/// Selects the child-index path, stopping at the closest existing node.
pub(super) fn go_to_path(editor: &mut Editor, path: &[usize]) -> NodeId {
    let mut node = editor.tree().root();
    for index in path {
        let Some(child) = editor
            .tree()
            .children(node)
            .and_then(|children| children.get(*index).copied())
        else {
            break;
        };
        node = child;
    }
    editor.select(node);
    node
}

/// Child indices from the root to the selected node.
pub(super) fn selected_path(editor: &Editor) -> Vec<usize> {
    let mut node = editor.selected();
    let mut path = Vec::new();
    while let Some(item) = editor.tree().node(node) {
        let Some(parent) = item.parent() else {
            break;
        };
        let Some(position) = editor
            .tree()
            .children(parent)
            .and_then(|children| children.iter().position(|child| *child == node))
        else {
            break;
        };
        path.push(position);
        node = parent;
    }
    path.reverse();
    path
}

/// Moves to the first child, if any.
pub(super) fn next_node(editor: &mut Editor) -> bool {
    let child = editor
        .tree()
        .children(editor.selected())
        .and_then(|children| children.first().copied());
    child.is_some_and(|id| editor.select(id))
}

/// Moves to the parent node, if any; the root stays put.
pub(super) fn previous_node(editor: &mut Editor) -> bool {
    let parent = editor
        .tree()
        .node(editor.selected())
        .and_then(|node| node.parent());
    parent.is_some_and(|id| editor.select(id))
}
