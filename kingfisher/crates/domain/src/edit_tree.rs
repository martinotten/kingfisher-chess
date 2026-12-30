//! Editing a game tree with selection, revision and bounded undo history.

mod apply_change;
mod build_plan;
mod format_shapes;
mod run_editor;

use std::fmt;

use crate::game_tree::{Glyph, NodeId, Outcome, RemovedBranch, StartPosition, Step, TreeError};

pub use format_shapes::{Shape, ShapeBrush};
pub use run_editor::Editor;

/// One command changing a tree.
#[derive(Clone, Debug)]
pub enum Edit {
    /// Plays a step at the selected node.
    Play(Step),
    /// Replaces the comment text of a node.
    SetComment {
        /// Target node.
        node: NodeId,
        /// New comment text; existing command markup is kept.
        text: String,
    },
    /// Toggles a numeric annotation glyph on a node.
    ToggleGlyph {
        /// Target node.
        node: NodeId,
        /// Glyph to toggle.
        glyph: Glyph,
    },
    /// Replaces all square and arrow highlights of a node.
    SetShapes {
        /// Target node.
        node: NodeId,
        /// New shapes.
        shapes: Vec<Shape>,
    },
    /// Moves a node to be the main line among its siblings.
    Promote(NodeId),
    /// Makes the path from the root to a node the main line.
    MakeMain(NodeId),
    /// Removes a node and its descendants.
    Delete(NodeId),
    /// Sets a tag, replacing its first occurrence or appending it.
    SetTag {
        /// Tag name.
        name: String,
        /// Tag value; empty removes the tag.
        value: String,
    },
    /// Removes all tags with a name.
    RemoveTag {
        /// Tag name.
        name: String,
    },
    /// Sets the game outcome and updates the Result tag.
    SetOutcome(Outcome),
    /// Replaces the start position and empties the tree.
    ReplaceStart(StartPosition),
    /// Attaches a previously removed branch.
    Attach {
        /// New parent node.
        parent: NodeId,
        /// Position among the parent's children.
        slot: usize,
        /// Branch to attach.
        branch: RemovedBranch,
    },
}

/// Errors from applying an edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The referenced node does not exist.
    UnknownNode(NodeId),
    /// The root cannot be removed or promoted.
    RootNotRemovable,
    /// A tree operation failed.
    Tree(TreeError),
    /// A child order is not a permutation of the current children.
    InvalidChildren,
    /// A tag name is empty or contains characters PGN does not allow.
    InvalidTagName(String),
    /// A tag value is invalid for that tag, such as a non-result Result.
    InvalidTagValue(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNode(id) => write!(f, "unknown node {id}"),
            Self::RootNotRemovable => f.write_str("the root cannot be removed"),
            Self::Tree(error) => write!(f, "{error}"),
            Self::InvalidChildren => f.write_str("invalid child order"),
            Self::InvalidTagName(name) => write!(f, "invalid tag name: {name}"),
            Self::InvalidTagValue(value) => write!(f, "invalid tag value: {value}"),
        }
    }
}

impl std::error::Error for EditError {}

impl From<TreeError> for EditError {
    fn from(error: TreeError) -> Self {
        Self::Tree(error)
    }
}

/// A content revision of an editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Revision(u64);

impl Revision {
    /// The numeric value, mainly for display and tests.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<u64> for Revision {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What applying an edit did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// Whether the tree content changed.
    pub changed: bool,
    /// The newly created node, if any.
    pub created: Option<NodeId>,
}

#[cfg(test)]
mod tests;
