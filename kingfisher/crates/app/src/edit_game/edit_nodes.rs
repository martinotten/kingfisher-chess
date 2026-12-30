//! Node edits: promote, make main, delete, comments, glyphs, shapes and tags.

use kingfisher_domain::edit_tree::{Applied, Edit, Shape};
use kingfisher_domain::game_tree::{Glyph, NodeId, Outcome};

use super::{EditGameError, EditedGame};

impl EditedGame {
    /// Promotes `node` to be the main line among its siblings.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown nodes or the root.
    pub fn promote(&mut self, node: NodeId) -> Result<Applied, EditGameError> {
        self.apply(Edit::Promote(node))
    }

    /// Makes the path to `node` the main line.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown nodes.
    pub fn make_main(&mut self, node: NodeId) -> Result<Applied, EditGameError> {
        self.apply(Edit::MakeMain(node))
    }

    /// Deletes `node` and its descendants.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown nodes or the root.
    pub fn delete(&mut self, node: NodeId) -> Result<Applied, EditGameError> {
        self.apply(Edit::Delete(node))
    }

    /// Replaces the comment text of `node`, keeping command markup.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown node.
    pub fn set_comment(&mut self, node: NodeId, text: &str) -> Result<Applied, EditGameError> {
        self.apply(Edit::SetComment {
            node,
            text: text.to_owned(),
        })
    }

    /// Toggles one numeric annotation glyph on `node`.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown node.
    pub fn toggle_glyph(&mut self, node: NodeId, glyph: Glyph) -> Result<Applied, EditGameError> {
        self.apply(Edit::ToggleGlyph { node, glyph })
    }

    /// Replaces all square and arrow highlights of `node`.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown node.
    pub fn set_shapes(
        &mut self,
        node: NodeId,
        shapes: Vec<Shape>,
    ) -> Result<Applied, EditGameError> {
        self.apply(Edit::SetShapes { node, shapes })
    }

    /// Sets a tag, or removes it when `value` is empty.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid tag names or values.
    pub fn set_tag(&mut self, name: &str, value: &str) -> Result<Applied, EditGameError> {
        self.apply(Edit::SetTag {
            name: name.to_owned(),
            value: value.to_owned(),
        })
    }

    /// Removes all tags named `name`.
    ///
    /// # Errors
    ///
    /// Returns an error for a start tag name.
    pub fn remove_tag(&mut self, name: &str) -> Result<Applied, EditGameError> {
        self.apply(Edit::RemoveTag {
            name: name.to_owned(),
        })
    }

    /// Sets the game result and its Result tag.
    ///
    /// # Errors
    ///
    /// Returns an error when the edit cannot be applied.
    pub fn set_outcome(&mut self, outcome: Outcome) -> Result<Applied, EditGameError> {
        self.apply(Edit::SetOutcome(outcome))
    }
}
