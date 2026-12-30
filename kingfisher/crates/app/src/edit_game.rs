//! The editor of one game tab, its board setup and its notation list.
//!
//! `EditedGame` wraps the domain editor with the game's origin, save point,
//! orientation and a notation projection cached per content revision.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use kingfisher_domain::edit_tree::{Applied, Edit, Editor, Revision, Shape};
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, Outcome, StartPosition, Step};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use shakmaty::{Chess, Move};

mod edit_start;
mod error;
mod navigate_node;
mod play_step;
mod read_notation;
#[cfg(test)]
mod tests;

pub use edit_start::BoardSetup;
pub use error::{EditGameError, FenProblem, PositionProblem};
pub use play_step::PlayChoice;
pub use read_notation::NotationItem;

use crate::open_game::{FilePlace, OpenedGame};

/// Which side of the board is at the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Orientation {
    /// White at the bottom.
    #[default]
    White,
    /// Black at the bottom.
    Black,
}

/// A game opened from a database game, kept for later database flows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DatabasePlace {
    /// Path of the database file.
    pub path: PathBuf,
    /// Identifier of the game inside the database.
    pub game_id: u64,
}

/// Where a game came from.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GameOrigin {
    /// A new, pasted or otherwise standalone game without a file yet.
    #[default]
    New,
    /// A game inside a PGN file.
    File(FilePlace),
    /// A game inside a database.
    Database(DatabasePlace),
}

struct CachedNotation {
    revision: Revision,
    items: Arc<Vec<NotationItem>>,
}

struct CachedPgn {
    revision: Revision,
    text: Arc<String>,
}

/// One editable game with all state needed by the board and notation views.
pub struct EditedGame {
    editor: Editor,
    origin: GameOrigin,
    saved_revision: Option<Revision>,
    orientation: Orientation,
    notation: Mutex<Option<CachedNotation>>,
    pgn_cache: Mutex<Option<CachedPgn>>,
}

impl Default for EditedGame {
    fn default() -> Self {
        Self::new()
    }
}

impl EditedGame {
    /// An empty game at the standard starting position.
    pub fn new() -> Self {
        Self::from_parts(
            Editor::new(GameTree::new(StartPosition::standard())),
            GameOrigin::New,
            false,
        )
    }

    /// A clean game opened from a PGN file.
    pub fn from_opened(opened: OpenedGame) -> Self {
        Self::from_parts(
            Editor::new(opened.tree),
            GameOrigin::File(opened.place),
            false,
        )
    }

    /// A clean standalone game built from a tree.
    pub fn from_tree(tree: GameTree) -> Self {
        Self::from_parts(Editor::new(tree), GameOrigin::New, false)
    }

    /// A game restored from a session. `unsaved` marks the current revision
    /// as never saved, so closing asks before discarding it.
    pub fn from_restored(tree: GameTree, origin: GameOrigin, unsaved: bool) -> Self {
        Self::from_parts(Editor::new(tree), origin, unsaved)
    }

    fn from_parts(editor: Editor, origin: GameOrigin, unsaved: bool) -> Self {
        let saved_revision = if unsaved {
            None
        } else {
            Some(editor.revision())
        };
        Self {
            editor,
            origin,
            saved_revision,
            orientation: Orientation::White,
            notation: Mutex::new(None),
            pgn_cache: Mutex::new(None),
        }
    }

    fn lock_notation(&self) -> MutexGuard<'_, Option<CachedNotation>> {
        match self.notation.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn lock_pgn(&self) -> MutexGuard<'_, Option<CachedPgn>> {
        match self.pgn_cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// The current tree.
    pub const fn tree(&self) -> &GameTree {
        self.editor.tree()
    }

    /// Where the game came from.
    pub const fn origin(&self) -> &GameOrigin {
        &self.origin
    }

    /// Replaces the origin after save-as or another flow re-associates it.
    pub fn set_origin(&mut self, origin: GameOrigin) {
        self.origin = origin;
    }

    /// The current content revision.
    pub const fn revision(&self) -> Revision {
        self.editor.revision()
    }

    /// The content revision that was last saved, if it was ever saved.
    pub const fn saved_revision(&self) -> Option<Revision> {
        self.saved_revision
    }

    /// Whether the content differs from the last saved revision.
    pub fn is_unsaved(&self) -> bool {
        self.saved_revision != Some(self.editor.revision())
    }

    /// Marks `revision` as saved. Later edits stay unsaved.
    pub fn mark_saved(&mut self, revision: Revision) {
        self.saved_revision = Some(revision);
    }

    /// Board orientation.
    pub const fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Sets the board orientation without changing the content.
    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
    }

    /// Flips the board orientation without changing the content.
    pub fn flip(&mut self) {
        self.orientation = match self.orientation {
            Orientation::White => Orientation::Black,
            Orientation::Black => Orientation::White,
        };
    }

    /// The selected node.
    pub const fn selected(&self) -> NodeId {
        self.editor.selected()
    }

    /// The position at the selected node.
    pub fn position(&self) -> &Chess {
        self.tree()
            .node(self.selected())
            .map(|node| node.position())
            .unwrap_or_else(|| self.tree().start().position())
    }

    /// The step leading to the selected node, or `None` at the root.
    pub fn last_move(&self) -> Option<Step> {
        self.tree()
            .node(self.selected())
            .and_then(|node| node.step())
    }

    /// The current PGN text with all annotations, cached per revision.
    pub fn pgn(&self) -> String {
        self.cached_pgn().as_str().to_owned()
    }

    /// The cached PGN text for the current revision, shared cheaply.
    pub fn cached_pgn(&self) -> Arc<String> {
        let revision = self.revision();
        let mut guard = self.lock_pgn();
        if let Some(cached) = guard.as_ref()
            && cached.revision == revision
        {
            return Arc::clone(&cached.text);
        }
        let text = Arc::new(write_pgn(self.tree(), PgnOptions::default()));
        *guard = Some(CachedPgn {
            revision,
            text: Arc::clone(&text),
        });
        text
    }

    /// The current PGN text using export options.
    pub fn pgn_with(&self, options: PgnOptions) -> String {
        write_pgn(self.tree(), options)
    }

    /// The cached flat notation list for the current revision.
    pub fn notation(&self) -> Arc<Vec<NotationItem>> {
        let revision = self.revision();
        let mut guard = self.lock_notation();
        if let Some(cached) = guard.as_ref()
            && cached.revision == revision
        {
            return Arc::clone(&cached.items);
        }
        let items = Arc::new(read_notation::build_notation(self.tree()));
        *guard = Some(CachedNotation {
            revision,
            items: Arc::clone(&items),
        });
        items
    }

    /// Applies one domain edit directly.
    ///
    /// # Errors
    ///
    /// Returns the domain edit error when the edit is not valid.
    pub fn apply(&mut self, edit: Edit) -> Result<Applied, EditGameError> {
        self.editor.apply(edit).map_err(Into::into)
    }

    /// Plays a step below the selected node using `choice`.
    ///
    /// # Errors
    ///
    /// Returns [`EditGameError::Edit`] when the step is not legal.
    pub fn play_step(&mut self, step: Step, choice: PlayChoice) -> Result<Applied, EditGameError> {
        play_step::play_step(&mut self.editor, step, choice)
    }

    /// Plays a legal move below the selected node using `choice`.
    ///
    /// # Errors
    ///
    /// Returns [`EditGameError::Edit`] when the move is not legal.
    pub fn play_move(&mut self, mv: Move, choice: PlayChoice) -> Result<Applied, EditGameError> {
        self.play_step(Step::Move(mv), choice)
    }

    /// Selects an existing node. Selection never changes the revision.
    pub fn go_to(&mut self, node: NodeId) -> bool {
        self.editor.select(node)
    }

    /// Selects the child-index path, stopping at the closest node.
    pub fn go_to_path(&mut self, path: &[usize]) -> NodeId {
        navigate_node::go_to_path(&mut self.editor, path)
    }

    /// Child indices from the root to the selected node.
    pub fn selected_path(&self) -> Vec<usize> {
        navigate_node::selected_path(&self.editor)
    }

    /// Selects the start (the root, or the `Start` tag path).
    pub fn go_to_start(&mut self) -> NodeId {
        navigate_node::go_to_start(&mut self.editor)
    }

    /// Selects the end of the main line below the selection.
    pub fn go_to_end(&mut self) -> NodeId {
        navigate_node::go_to_end(&mut self.editor)
    }

    /// Moves to the first child, if any.
    pub fn next_move(&mut self) -> bool {
        navigate_node::next_node(&mut self.editor)
    }

    /// Moves to the parent, if any.
    pub fn previous_move(&mut self) -> bool {
        navigate_node::previous_node(&mut self.editor)
    }

    /// Moves to the next sibling variation.
    pub fn next_variation(&mut self) -> bool {
        navigate_node::next_variation(&mut self.editor)
    }

    /// Moves to the previous sibling variation.
    pub fn previous_variation(&mut self) -> bool {
        navigate_node::previous_variation(&mut self.editor)
    }

    /// Undoes one undo step. Returns false when there is none.
    pub fn undo(&mut self) -> bool {
        self.editor.undo()
    }

    /// Redoes one undone step. Returns false when there is none.
    pub fn redo(&mut self) -> bool {
        self.editor.redo()
    }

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

    /// The setup board for the current start position.
    ///
    /// # Errors
    ///
    /// Returns a FEN problem if the stored start cannot be read.
    pub fn start_setup(&self) -> Result<BoardSetup, EditGameError> {
        BoardSetup::from_start(self.tree().start())
    }

    /// Replaces the start position and empties the tree after validation.
    ///
    /// # Errors
    ///
    /// Returns shakmaty's typed reasons when the setup is illegal.
    pub fn replace_start(&mut self, setup: &BoardSetup) -> Result<Applied, EditGameError> {
        let start = setup.validate()?;
        self.apply(Edit::ReplaceStart(start))
    }

    /// Replaces the start position from a FEN after validation.
    ///
    /// # Errors
    ///
    /// Returns a FEN or position error when the FEN is not playable.
    pub fn replace_start_fen(&mut self, fen: &str) -> Result<Applied, EditGameError> {
        let setup = BoardSetup::from_fen(fen)?;
        self.replace_start(&setup)
    }
}
