//! Moving the selection through the tree without changing its content.

use kingfisher_domain::edit_tree::Editor;
use kingfisher_domain::game_tree::NodeId;

use super::EditedGame;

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

/// Selects the start of the current variation, up to the last branching move.
pub(super) fn go_to_variation_start(editor: &mut Editor) -> NodeId {
    let mut path = selected_path(editor);
    while path.last().is_some_and(|&index| index != 0) {
        path.pop();
    }
    while path.last().is_some_and(|&index| index == 0) {
        path.pop();
    }
    go_to_path(editor, &path)
}

/// Selects the end of the current variation by following mainline children.
pub(super) fn go_to_variation_end(editor: &mut Editor) -> NodeId {
    let mut path = selected_path(editor);
    let mut node = editor.selected();
    while let Some(child) = first_child(editor, node) {
        path.push(0);
        node = child;
    }
    select_path(editor, &path)
}

/// Selects the next branching point or leaf along the mainline children.
pub(super) fn next_branching_point(editor: &mut Editor) -> NodeId {
    let mut path = selected_path(editor);
    let mut node = editor.selected();
    if first_child(editor, node).is_none() {
        return node;
    }
    while let Some(child) = first_child(editor, node) {
        path.push(0);
        node = child;
        if child_count(editor, node) != 1 {
            break;
        }
    }
    select_path(editor, &path)
}

/// Selects the previous branching point, skipping single-child chains.
pub(super) fn previous_branching_point(editor: &mut Editor) -> NodeId {
    let mut path = selected_path(editor);
    let current = editor.selected();
    if path.is_empty() || first_child(editor, current).is_none() {
        return current;
    }
    loop {
        path.pop();
        let node = node_at_path(editor, &path);
        if child_count(editor, node) != 1 || path.is_empty() {
            break;
        }
    }
    select_path(editor, &path)
}

fn first_child(editor: &Editor, node: NodeId) -> Option<NodeId> {
    editor
        .tree()
        .children(node)
        .and_then(|children| children.first().copied())
}

fn child_count(editor: &Editor, node: NodeId) -> usize {
    editor.tree().children(node).map_or(0, <[NodeId]>::len)
}

fn node_at_path(editor: &Editor, path: &[usize]) -> NodeId {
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
    node
}

fn select_path(editor: &mut Editor, path: &[usize]) -> NodeId {
    let node = node_at_path(editor, path);
    editor.select(node);
    node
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

impl EditedGame {
    /// Selects an existing node. Selection never changes the revision.
    pub fn go_to(&mut self, node: NodeId) -> bool {
        self.editor.select(node)
    }

    /// Selects the child-index path, stopping at the closest node.
    pub fn go_to_path(&mut self, path: &[usize]) -> NodeId {
        go_to_path(&mut self.editor, path)
    }

    /// Child indices from the root to the selected node.
    pub fn selected_path(&self) -> Vec<usize> {
        selected_path(&self.editor)
    }

    /// Selects the start (the root, or the `Start` tag path).
    pub fn go_to_start(&mut self) -> NodeId {
        go_to_start(&mut self.editor)
    }

    /// Selects the end of the main line below the selection.
    pub fn go_to_end(&mut self) -> NodeId {
        go_to_end(&mut self.editor)
    }

    /// Selects the start of the current variation.
    pub fn go_to_variation_start(&mut self) -> NodeId {
        go_to_variation_start(&mut self.editor)
    }

    /// Selects the end of the current variation.
    pub fn go_to_variation_end(&mut self) -> NodeId {
        go_to_variation_end(&mut self.editor)
    }

    /// Selects the next branching point or leaf along the mainline children.
    pub fn next_branching_point(&mut self) -> NodeId {
        next_branching_point(&mut self.editor)
    }

    /// Selects the previous branching point, skipping single-child chains.
    pub fn previous_branching_point(&mut self) -> NodeId {
        previous_branching_point(&mut self.editor)
    }

    /// Moves to the first child, if any.
    pub fn next_move(&mut self) -> bool {
        next_node(&mut self.editor)
    }

    /// Moves to the parent, if any.
    pub fn previous_move(&mut self) -> bool {
        previous_node(&mut self.editor)
    }

    /// Moves to the next sibling variation.
    pub fn next_variation(&mut self) -> bool {
        next_variation(&mut self.editor)
    }

    /// Moves to the previous sibling variation.
    pub fn previous_variation(&mut self) -> bool {
        previous_variation(&mut self.editor)
    }
}
