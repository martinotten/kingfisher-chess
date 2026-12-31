use std::collections::HashMap;

use super::read_start::StartPosition;
use shakmaty::Chess;

use super::store_nodes::{Node, NodeId, Outcome, ROOT, Step, Tag, TreeError, is_escape_unread};

/// The complete root contents of a tree, used to undo a start replacement.
#[derive(Clone, Debug)]
pub(crate) struct RootState {
    pub(crate) start: StartPosition,
    pub(crate) root: Node,
    pub(crate) nodes: Vec<(NodeId, Node)>,
    pub(crate) movetext_unread: bool,
}

/// A tree of chess positions with stable node ids.
#[derive(Clone, Debug)]
pub struct GameTree {
    pub(crate) nodes: HashMap<NodeId, Node>,
    pub(crate) start: StartPosition,
    pub(crate) tags: Vec<Tag>,
    pub(crate) outcome: Outcome,
    pub(crate) next_id: u64,
    pub(crate) movetext_unread: bool,
}

impl GameTree {
    /// Creates a tree with only a root at `start`.
    pub fn new(start: StartPosition) -> Self {
        let root = Node::root(start.position());
        let mut nodes = HashMap::new();
        nodes.insert(ROOT, root);
        Self {
            nodes,
            tags: start.tags_for_writing(),
            start,
            outcome: Outcome::Unknown,
            next_id: 1,
            movetext_unread: false,
        }
    }

    /// Creates a tree with an explicit tag list, preserving the order.
    pub(crate) fn from_parts(start: StartPosition, tags: Vec<Tag>, outcome: Outcome) -> Self {
        let mut tree = Self {
            nodes: HashMap::new(),
            tags,
            start,
            outcome,
            next_id: 1,
            movetext_unread: false,
        };
        let node = Node::root(tree.start.position());
        tree.nodes.insert(ROOT, node);
        tree
    }

    /// The root id.
    pub const fn root(&self) -> NodeId {
        ROOT
    }

    /// Looks up a node by id.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(&id)
    }

    /// The starting position of the game.
    pub const fn start(&self) -> &StartPosition {
        &self.start
    }

    /// All tags in source order, including duplicates.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// Sets the complete tag list, used by the editor and parser.
    pub(crate) fn set_tags(&mut self, tags: Vec<Tag>) {
        self.tags = tags;
    }

    /// The outcome of the game.
    pub const fn outcome(&self) -> Outcome {
        self.outcome
    }

    /// Sets the outcome, used by the editor and parser.
    pub(crate) fn set_outcome(&mut self, outcome: Outcome) {
        self.outcome = outcome;
    }

    /// Adds `step` below `parent`, returning an existing child for the same
    /// step or creating a new node.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::UnknownNode`] for a missing parent and
    /// [`TreeError::IllegalStep`] when the step is not legal there.
    pub fn add_step(&mut self, parent: NodeId, step: Step) -> Result<NodeId, TreeError> {
        if !self.nodes.contains_key(&parent) {
            return Err(TreeError::UnknownNode(parent));
        }
        self.absorb_unread(parent);
        let node = self
            .nodes
            .get(&parent)
            .ok_or(TreeError::UnknownNode(parent))?;
        if let Some(existing) = node
            .children
            .iter()
            .copied()
            .find(|child| self.nodes.get(child).and_then(Node::step) == Some(step))
        {
            return Ok(existing);
        }
        self.add_step_distinct(parent, step)
    }

    /// Adds `step` as a new child even when a sibling has the same step.
    pub(crate) fn add_step_distinct(
        &mut self,
        parent: NodeId,
        step: Step,
    ) -> Result<NodeId, TreeError> {
        let parent_node = self
            .nodes
            .get(&parent)
            .ok_or(TreeError::UnknownNode(parent))?;
        let position = super::play_step::next_position(&parent_node.position, step)?;
        self.insert_step_child(parent, step, position)
    }

    /// Adds a parsed step already known to be legal.
    pub(crate) fn add_parsed_step_distinct(
        &mut self,
        parent: NodeId,
        step: Step,
    ) -> Result<NodeId, TreeError> {
        let parent_node = self
            .nodes
            .get(&parent)
            .ok_or(TreeError::UnknownNode(parent))?;
        let position = super::play_step::next_parsed_position(&parent_node.position, step)?;
        self.insert_step_child(parent, step, position)
    }

    fn insert_step_child(
        &mut self,
        parent: NodeId,
        step: Step,
        position: Chess,
    ) -> Result<NodeId, TreeError> {
        self.absorb_unread(parent);
        let id = NodeId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        let node = Node {
            parent: Some(parent),
            children: Vec::new(),
            step: Some(step),
            position,
            comments: Vec::new(),
            starting_comments: Vec::new(),
            glyphs: Vec::new(),
            unread: String::new(),
        };
        self.nodes.insert(id, node);
        if let Some(parent_node) = self.nodes.get_mut(&parent) {
            parent_node.children.push(id);
        }
        Ok(id)
    }

    /// Moves non-escape unread text into a comment before a child is added.
    pub(crate) fn absorb_unread(&mut self, parent: NodeId) {
        let Some(node) = self.nodes.get_mut(&parent) else {
            return;
        };
        if node.unread.is_empty() || is_escape_unread(&node.unread) {
            return;
        }
        let unread = std::mem::take(&mut node.unread);
        node.comments.push(unread);
    }

    /// Appends unread source text without ever leaving children beside
    /// non-escape unread text.
    pub(crate) fn append_unread(&mut self, id: NodeId, raw: &str) {
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        if raw.is_empty() {
            return;
        }
        if node.children.is_empty() || is_escape_unread(raw) {
            node.unread.push_str(raw);
        } else {
            node.comments.push(raw.to_string());
        }
    }

    /// Appends a prepared node branch, used when restoring and attaching.
    pub(crate) fn insert_node(&mut self, id: NodeId, node: Node) {
        if id.0 >= self.next_id {
            self.next_id = id.0.saturating_add(1);
        }
        self.nodes.insert(id, node);
    }

    /// Replaces the start position and empties the tree, returning the old
    /// root state so the change can be undone.
    pub(crate) fn replace_start(&mut self, start: StartPosition) -> RootState {
        let old_start = std::mem::replace(&mut self.start, start);
        let old_flag = std::mem::replace(&mut self.movetext_unread, false);
        let old_root = self
            .nodes
            .remove(&ROOT)
            .unwrap_or_else(|| Node::root(self.start.position()));
        let old_nodes: Vec<(NodeId, Node)> = self.nodes.drain().collect();
        self.nodes.insert(ROOT, Node::root(self.start.position()));
        RootState {
            start: old_start,
            root: old_root,
            nodes: old_nodes,
            movetext_unread: old_flag,
        }
    }

    /// Swaps the complete root state with `state`, returning the old one.
    pub(crate) fn swap_root_state(&mut self, state: RootState) -> RootState {
        let current = self.replace_start(state.start);
        self.movetext_unread = state.movetext_unread;
        self.nodes.extend(state.nodes);
        self.nodes.insert(ROOT, state.root);
        for id in self.nodes.keys().copied().collect::<Vec<_>>() {
            if id.0 >= self.next_id {
                self.next_id = id.0.saturating_add(1);
            }
        }
        current
    }
}
