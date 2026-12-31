use crate::game_tree::{GameTree, Glyph, NodeId, Outcome, RemovedBranch, StartPosition, Step, Tag};

use super::EditError;

/// One reversible primitive change of a tree.
#[derive(Debug)]
pub(super) enum Change {
    Comments {
        node: NodeId,
        starting: bool,
        comments: Vec<String>,
    },
    Glyphs {
        node: NodeId,
        glyphs: Vec<Glyph>,
    },
    Tags {
        tags: Vec<Tag>,
        outcome: Outcome,
    },
    Children {
        parent: NodeId,
        children: Vec<NodeId>,
    },
    AddStep {
        parent: NodeId,
        step: Step,
    },
    Remove {
        node: NodeId,
    },
    Restore {
        branch: Box<RemovedBranch>,
    },
    Start {
        start: StartPosition,
    },
    Unread {
        node: NodeId,
        unread: String,
    },
    Root {
        state: Box<crate::game_tree::RootState>,
    },
}

impl Change {
    pub(super) fn apply(self, tree: &mut GameTree) -> Result<Change, EditError> {
        match self {
            Change::Comments {
                node,
                starting,
                comments,
            } => swap_comments(tree, node, starting, comments),
            Change::Glyphs { node, glyphs } => swap_glyphs(tree, node, glyphs),
            Change::Tags { tags, outcome } => Ok(swap_tags(tree, tags, outcome)),
            Change::Children { parent, children } => swap_children(tree, parent, children),
            Change::AddStep { parent, step } => {
                let node = tree.add_step_distinct(parent, step)?;
                Ok(Change::Remove { node })
            }
            Change::Remove { node } => {
                let branch = tree.remove(node)?;
                Ok(Change::Restore {
                    branch: Box::new(branch),
                })
            }
            Change::Restore { branch } => {
                let node = branch.root();
                tree.restore(*branch)?;
                Ok(Change::Remove { node })
            }
            Change::Start { start } => {
                let state = tree.replace_start(start);
                Ok(Change::Root {
                    state: Box::new(state),
                })
            }
            Change::Unread { node, unread } => swap_unread(tree, node, unread),
            Change::Root { state } => {
                let old = tree.swap_root_state(*state);
                Ok(Change::Root {
                    state: Box::new(old),
                })
            }
        }
    }

    pub(super) fn weight(&self) -> usize {
        match self {
            Change::Comments { comments, .. } => {
                comments.iter().map(String::len).sum::<usize>() + 64
            }
            Change::Glyphs { glyphs, .. } => glyphs.len() + 64,
            Change::Tags { tags, .. } => {
                tags.iter()
                    .map(|tag| tag.name.len() + tag.value.len())
                    .sum::<usize>()
                    + 64
            }
            Change::Children { children, .. } => children.len() * 8 + 64,
            Change::AddStep { .. } => 64,
            Change::Remove { .. } => 64,
            Change::Restore { branch } => branch_weight(branch),
            Change::Start { .. } => 64,
            Change::Unread { unread, .. } => unread.len() + 64,
            Change::Root { state } => state.nodes.len() * 256 + 256 + state.start.fen().len(),
        }
    }
}

fn branch_weight(branch: &RemovedBranch) -> usize {
    let nodes = branch.len() * 256;
    nodes.saturating_add(128)
}

fn swap_comments(
    tree: &mut GameTree,
    node: NodeId,
    starting: bool,
    comments: Vec<String>,
) -> Result<Change, EditError> {
    let node_ref = tree.node_mut(node).ok_or(EditError::UnknownNode(node))?;
    let slot = if starting {
        &mut node_ref.starting_comments
    } else {
        &mut node_ref.comments
    };
    let old = std::mem::replace(slot, comments);
    Ok(Change::Comments {
        node,
        starting,
        comments: old,
    })
}

fn swap_glyphs(tree: &mut GameTree, node: NodeId, glyphs: Vec<Glyph>) -> Result<Change, EditError> {
    let node_ref = tree.node_mut(node).ok_or(EditError::UnknownNode(node))?;
    let old = std::mem::replace(&mut node_ref.glyphs, glyphs);
    Ok(Change::Glyphs { node, glyphs: old })
}

fn swap_unread(tree: &mut GameTree, node: NodeId, unread: String) -> Result<Change, EditError> {
    let node_ref = tree.node_mut(node).ok_or(EditError::UnknownNode(node))?;
    let old = std::mem::replace(&mut node_ref.unread, unread);
    Ok(Change::Unread { node, unread: old })
}

fn swap_tags(tree: &mut GameTree, tags: Vec<Tag>, outcome: Outcome) -> Change {
    let old_tags = tree.tags().to_vec();
    let old_outcome = tree.outcome();
    tree.set_tags(tags);
    tree.set_outcome(outcome);
    Change::Tags {
        tags: old_tags,
        outcome: old_outcome,
    }
}

fn swap_children(
    tree: &mut GameTree,
    parent: NodeId,
    children: Vec<NodeId>,
) -> Result<Change, EditError> {
    let parent_node = tree.node(parent).ok_or(EditError::UnknownNode(parent))?;
    let old = parent_node.children().to_vec();
    if !is_permutation(&old, &children) {
        return Err(EditError::InvalidChildren);
    }
    if let Some(node) = tree.node_mut(parent) {
        node.children = children;
    }
    Ok(Change::Children {
        parent,
        children: old,
    })
}

fn is_permutation(old: &[NodeId], new: &[NodeId]) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let mut sorted_old = old.to_vec();
    sorted_old.sort_unstable();
    let mut sorted_new = new.to_vec();
    sorted_new.sort_unstable();
    sorted_old == sorted_new
}

/// Applies changes in order and returns the inverse changes in reverse order.
pub(super) fn apply_change(
    tree: &mut GameTree,
    changes: Vec<Change>,
) -> Result<Vec<Change>, EditError> {
    let mut inverses = Vec::new();
    for change in changes {
        match change.apply(tree) {
            Ok(inverse) => inverses.push(inverse),
            Err(error) => {
                rollback(tree, inverses);
                return Err(error);
            }
        }
    }
    inverses.reverse();
    Ok(inverses)
}

pub(super) fn rollback(tree: &mut GameTree, inverses: Vec<Change>) {
    for inverse in inverses.into_iter().rev() {
        let result = inverse.apply(tree);
        debug_assert!(result.is_ok(), "failed to roll back a tree change");
    }
}
