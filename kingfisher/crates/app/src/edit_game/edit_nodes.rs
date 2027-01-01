//! Node edits: delete, comments, glyphs, shapes and tags.

use kingfisher_domain::edit_tree::{Applied, Edit, EditError, Shape};
use kingfisher_domain::game_tree::{NodeId, Outcome};

use super::EditedGame;

impl EditedGame {
    /// Deletes `node` and its descendants.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown nodes or the root.
    pub fn delete(&mut self, node: NodeId) -> Result<Applied, EditError> {
        self.apply(Edit::Delete(node))
    }

    /// Replaces all square and arrow highlights of `node`.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown node.
    pub fn set_shapes(&mut self, node: NodeId, shapes: Vec<Shape>) -> Result<Applied, EditError> {
        self.apply(Edit::SetShapes { node, shapes })
    }

    /// Removes all tags named `name`.
    ///
    /// # Errors
    ///
    /// Returns an error for a start tag name.
    pub fn remove_tag(&mut self, name: &str) -> Result<Applied, EditError> {
        self.apply(Edit::RemoveTag {
            name: name.to_owned(),
        })
    }

    /// Sets the game result and its Result tag.
    ///
    /// # Errors
    ///
    /// Returns an error when the edit cannot be applied.
    pub fn set_outcome(&mut self, outcome: Outcome) -> Result<Applied, EditError> {
        self.apply(Edit::SetOutcome(outcome))
    }
}
