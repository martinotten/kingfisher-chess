//! Editing a game tree with selection, revision and bounded undo history.

mod apply_change;
mod build_plan;
mod play_placed;
mod run_editor;

use std::fmt;

use crate::game_tree::{Glyph, NodeId, Outcome, RemovedBranch, StartPosition, Step, TreeError};

pub use crate::read_comment::{Shape, ShapeBrush};
pub use run_editor::Editor;

/// Where a played step is placed when the selected node already has children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayPlace {
    /// Append as an alternative variation (or select the existing child).
    Variation,
    /// Make it the first child (main line).
    MainLine,
    /// Replace the existing main-line next move and its continuation.
    Overwrite,
}

/// One command changing a tree.
#[derive(Clone, Debug)]
pub enum Edit {
    /// Plays a step at the selected node with an explicit placement, as one
    /// undo step.
    Play {
        /// The step to play.
        step: Step,
        /// How the step joins the children of the selected node.
        place: PlayPlace,
    },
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
    /// Replaces the complete comment list of a node, keeping each comment separate.
    SetComments {
        /// Target node.
        node: NodeId,
        /// New comments in display order.
        comments: Vec<String>,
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
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The referenced node does not exist.
    #[error("unknown node {0}")]
    UnknownNode(NodeId),
    /// The root cannot be removed or promoted.
    #[error("the root cannot be removed")]
    RootNotRemovable,
    /// A tree operation failed.
    #[error("{0}")]
    Tree(#[from] TreeError),
    /// A child order is not a permutation of the current children.
    #[error("invalid child order")]
    InvalidChildren,
    /// A tag name is empty or contains characters PGN does not allow.
    #[error("invalid tag name: {0}")]
    InvalidTagName(String),
    /// A tag value is invalid for that tag, such as a non-result Result.
    #[error("invalid tag value: {0}")]
    InvalidTagValue(String),
    /// Start tags must be changed through `ReplaceStart`.
    #[error("start tags must be changed with ReplaceStart")]
    StartTag,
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
