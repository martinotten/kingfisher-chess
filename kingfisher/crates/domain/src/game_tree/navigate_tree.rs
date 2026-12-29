use shakmaty::{Chess, EnPassantMode};

use super::play_step::same_position;
use super::store_tree::{GameTree, Node, NodeId, Outcome, ROOT, StartPosition, Step, Tag};

impl Node {
    pub(crate) fn root(position: &Chess) -> Self {
        Self {
            parent: None,
            children: Vec::new(),
            step: None,
            position: position.clone(),
            comments: Vec::new(),
            starting_comments: Vec::new(),
            glyphs: Vec::new(),
            unread: String::new(),
        }
    }

    /// Whether this node is the tree root.
    pub const fn is_root(&self) -> bool {
        self.parent.is_none()
    }
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.step == other.step
            && self.comments == other.comments
            && self.starting_comments == other.starting_comments
            && self.glyphs == other.glyphs
            && self.unread == other.unread
            && same_position(&self.position, &other.position)
    }
}

impl Eq for Node {}

impl PartialEq for GameTree {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start
            && self.tags == other.tags
            && self.outcome == other.outcome
            && same_structure(self, other)
    }
}

impl Eq for GameTree {}

fn same_structure(left: &GameTree, right: &GameTree) -> bool {
    let mut pending = vec![(ROOT, ROOT)];
    while let Some((left_id, right_id)) = pending.pop() {
        let (Some(left_node), Some(right_node)) = (left.node(left_id), right.node(right_id)) else {
            return false;
        };
        if left_node != right_node || left_node.children.len() != right_node.children.len() {
            return false;
        }
        pending.extend(
            left_node
                .children
                .iter()
                .copied()
                .zip(right_node.children.iter().copied()),
        );
    }
    true
}

/// Preorder iterator over the descendants of a node.
pub struct TreeIter<'a> {
    tree: &'a GameTree,
    pending: Vec<NodeId>,
}

impl Iterator for TreeIter<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.pending.pop()?;
        if let Some(node) = self.tree.node(id) {
            self.pending.extend(node.children.iter().rev().copied());
        }
        Some(id)
    }
}

impl GameTree {
    /// Walks from the root down the main line, including the root.
    pub fn main_line(&self) -> impl Iterator<Item = NodeId> + '_ {
        let mut next = Some(ROOT);
        std::iter::from_fn(move || {
            let id = next?;
            next = self
                .node(id)
                .and_then(|node| node.children.first().copied());
            Some(id)
        })
    }

    /// All nodes below `id` in preorder, excluding `id` itself.
    pub fn descendants(&self, id: NodeId) -> Option<TreeIter<'_>> {
        let node = self.node(id)?;
        let pending: Vec<NodeId> = node.children.iter().rev().copied().collect();
        Some(TreeIter {
            tree: self,
            pending,
        })
    }

    /// The path from the root to `id`, including both ends.
    pub fn path_to(&self, id: NodeId) -> Option<Vec<NodeId>> {
        let mut path = Vec::new();
        let mut current = Some(id);
        while let Some(next) = current {
            let node = self.node(next)?;
            path.push(next);
            current = node.parent;
        }
        path.reverse();
        Some(path)
    }

    /// Number of steps from the root to `id`; the root has depth zero.
    pub fn depth(&self, id: NodeId) -> Option<usize> {
        self.path_to(id).map(|path| path.len().saturating_sub(1))
    }

    /// Alias of [`Self::depth`], counted in plies.
    pub fn ply(&self, id: NodeId) -> Option<usize> {
        self.depth(id)
    }

    /// Children of a node; the first is the main line.
    pub fn children(&self, id: NodeId) -> Option<&[NodeId]> {
        self.node(id).map(|node| node.children.as_slice())
    }

    /// The non-main-line alternatives below a node.
    pub fn variations(&self, id: NodeId) -> Option<&[NodeId]> {
        self.node(id).map(|node| {
            node.children
                .split_first()
                .map_or(&[] as &[NodeId], |(_, rest)| rest)
        })
    }

    fn sibling_position(&self, id: NodeId) -> Option<(NodeId, usize)> {
        let node = self.node(id)?;
        let parent = node.parent?;
        let parent_node = self.node(parent)?;
        let slot = parent_node.children.iter().position(|child| *child == id)?;
        Some((parent, slot))
    }

    /// The next sibling of `id` under the same parent.
    pub fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        let (parent, slot) = self.sibling_position(id)?;
        self.node(parent)?.children.get(slot + 1).copied()
    }

    /// The previous sibling of `id` under the same parent.
    pub fn previous_sibling(&self, id: NodeId) -> Option<NodeId> {
        let (parent, slot) = self.sibling_position(id)?;
        if slot == 0 {
            return None;
        }
        self.node(parent)?.children.get(slot - 1).copied()
    }

    /// Builds a FEN of a node's position with all castling and en passant
    /// information, for comparisons and display.
    pub fn position_fen(&self, id: NodeId) -> Option<String> {
        self.node(id).map(|node| {
            shakmaty::fen::Fen::from_position(&node.position, EnPassantMode::Legal).to_string()
        })
    }

    pub(crate) fn set_start_parts(&mut self, start: StartPosition) {
        self.start = start;
    }

    pub(crate) fn replace_tags(&mut self, tags: Vec<Tag>, outcome: Outcome) {
        self.tags = tags;
        self.outcome = outcome;
    }

    pub(crate) fn node_step(&self, id: NodeId) -> Option<Step> {
        self.node(id).and_then(Node::step)
    }
}
