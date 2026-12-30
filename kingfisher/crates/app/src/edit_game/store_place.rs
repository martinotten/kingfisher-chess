//! Origin, save point and file issue of an edited game.

use kingfisher_domain::edit_tree::Revision;

use crate::locate_game::{FilePlace, TabIssue, WriteOrder};

use super::{EditedGame, GameOrigin};

impl EditedGame {
    /// Where the game came from.
    pub const fn origin(&self) -> &GameOrigin {
        &self.origin
    }

    /// Order of the newest save applied to this game, if any.
    pub const fn saved_order(&self) -> Option<WriteOrder> {
        self.saved_order
    }

    /// File problem found while restoring or checking this game's file.
    pub const fn file_issue(&self) -> Option<&TabIssue> {
        self.file_issue.as_ref()
    }

    /// Replaces the file problem of this game.
    pub fn set_file_issue(&mut self, issue: Option<TabIssue>) {
        self.file_issue = issue;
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

    /// Applies a finished save if it is newer than the last applied write of
    /// this game, whatever content revision it captured.
    pub fn apply_saved_place(
        &mut self,
        revision: Revision,
        place: FilePlace,
        order: WriteOrder,
    ) -> bool {
        if self.saved_order.is_some_and(|last| order <= last) {
            return false;
        }
        self.origin = GameOrigin::File(place);
        self.saved_revision = Some(revision);
        self.saved_order = Some(order);
        self.file_issue = None;
        true
    }

    /// Updates the file stamp when another game of the same file was saved.
    pub fn update_file_stamp(&mut self, saved: &FilePlace) {
        if let GameOrigin::File(place) = &mut self.origin
            && place.path == saved.path
        {
            place.stamp = saved.stamp;
        }
    }
}
