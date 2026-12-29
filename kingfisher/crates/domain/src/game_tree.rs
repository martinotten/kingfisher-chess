//! The editable move tree: nodes with stable ids, moves, null moves,
//! comments, glyphs, tags and the game outcome.
//!
//! Every node except the root hangs off exactly one parent. A step that
//! already exists as a child is reused, and node ids are never handed out
//! twice in one tree, even after a removal is undone.

mod navigate_tree;
mod play_step;
mod remove_branch;
mod store_tree;

pub use navigate_tree::TreeIter;

pub use store_tree::{
    GameTree, Glyph, INITIAL_FEN, Node, NodeId, Outcome, RemovedBranch, StartPosition, Step, Tag,
    TreeError,
};

#[cfg(test)]
mod tests;
