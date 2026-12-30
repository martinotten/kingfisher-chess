use super::play_step::{next_position, same_position};
use super::store_nodes::{Node, NodeId, ROOT, RemovedBranch, TreeError};
use super::store_tree::GameTree;

impl GameTree {
    /// Removes `id` and its subtree, returning a branch that can be restored
    /// with the same node ids.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::RootNotRemovable`] for the root,
    /// [`TreeError::UnknownNode`] for an unknown id, or
    /// [`TreeError::BranchConflict`] if the parent link is inconsistent.
    pub fn remove(&mut self, id: NodeId) -> Result<RemovedBranch, TreeError> {
        if id == ROOT {
            return Err(TreeError::RootNotRemovable);
        }
        let node = self.node(id).ok_or(TreeError::UnknownNode(id))?;
        let parent = node.parent.ok_or(TreeError::RootNotRemovable)?;
        let slot = self
            .node(parent)
            .and_then(|parent_node| parent_node.children.iter().position(|child| *child == id))
            .ok_or(TreeError::BranchConflict)?;
        if let Some(parent_node) = self.nodes.get_mut(&parent) {
            parent_node.children.remove(slot);
        }
        let nodes = self.collect_subtree(id);
        Ok(RemovedBranch {
            parent,
            slot,
            root: id,
            nodes,
        })
    }

    fn collect_subtree(&mut self, root: NodeId) -> Vec<(NodeId, Node)> {
        let mut nodes = Vec::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if let Some(node) = self.nodes.remove(&id) {
                pending.extend(node.children.iter().rev().copied());
                nodes.push((id, node));
            }
        }
        nodes
    }

    /// Restores a branch removed from this tree at its old place.
    ///
    /// # Errors
    ///
    /// Returns a [`TreeError`] if the branch conflicts with the current tree.
    pub fn restore(&mut self, branch: RemovedBranch) -> Result<NodeId, TreeError> {
        self.attach(branch.parent, branch.slot, branch)
    }

    /// Inserts a removed branch below `parent` at `slot`.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::UnknownNode`], [`TreeError::BranchConflict`] or
    /// [`TreeError::IncompatiblePosition`] without changing the tree.
    pub fn attach(
        &mut self,
        parent: NodeId,
        slot: usize,
        branch: RemovedBranch,
    ) -> Result<NodeId, TreeError> {
        self.check_attach(parent, slot, &branch)?;
        let root_id = branch.root;
        let mut children = branch.nodes;
        if let Some((_, first)) = children.first_mut() {
            first.parent = Some(parent);
        } else {
            return Err(TreeError::BranchConflict);
        }
        if let Some(parent_node) = self.nodes.get_mut(&parent) {
            parent_node.children.insert(slot, root_id);
        } else {
            return Err(TreeError::UnknownNode(parent));
        }
        for (id, node) in children {
            self.insert_node(id, node);
        }
        Ok(root_id)
    }

    fn check_attach(
        &self,
        parent: NodeId,
        slot: usize,
        branch: &RemovedBranch,
    ) -> Result<(), TreeError> {
        let parent_node = self.node(parent).ok_or(TreeError::UnknownNode(parent))?;
        if branch.nodes.is_empty() || slot > parent_node.children.len() {
            return Err(TreeError::BranchConflict);
        }
        if branch
            .nodes
            .iter()
            .any(|(id, _)| self.nodes.contains_key(id))
        {
            return Err(TreeError::BranchConflict);
        }
        let root_node = branch
            .nodes
            .iter()
            .find(|(id, _)| *id == branch.root)
            .map(|(_, node)| node)
            .ok_or(TreeError::BranchConflict)?;
        check_step_fits(parent_node, root_node)
    }
}

fn check_step_fits(parent: &Node, root: &Node) -> Result<(), TreeError> {
    let step = root.step().ok_or(TreeError::IncompatiblePosition)?;
    let next =
        next_position(&parent.position, step).map_err(|_| TreeError::IncompatiblePosition)?;
    if same_position(&next, &root.position) {
        Ok(())
    } else {
        Err(TreeError::IncompatiblePosition)
    }
}
