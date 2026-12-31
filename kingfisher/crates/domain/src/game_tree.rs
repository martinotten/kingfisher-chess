//! The editable move tree: nodes with stable ids, moves, null moves,
//! comments, glyphs, tags and the game outcome.
//!
//! Every node except the root hangs off exactly one parent. A step that
//! already exists as a child is reused, and node ids are never handed out
//! twice in one tree, even after a removal is undone.

mod describe_glyph;
mod navigate_tree;
mod play_step;
mod read_start;
mod remove_branch;
mod store_nodes;
mod store_tree;

pub use navigate_tree::TreeIter;
pub use read_start::{INITIAL_FEN, StartPosition};
pub(crate) use store_nodes::is_escape_unread;
pub use store_nodes::{Glyph, Node, NodeId, Outcome, RemovedBranch, Step, Tag, TreeError};
pub use store_tree::GameTree;
pub(crate) use store_tree::RootState;

#[cfg(test)]
mod tests;
