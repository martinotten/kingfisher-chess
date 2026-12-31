//! Locating a game inside a decoded PGN file and keeping its place.
//!
//! A game is found again by its content fingerprint, not only by its number,
//! so unrelated edits elsewhere in the file do not lose it. A file keeps its
//! encoding, byte order mark and line endings so an in-place save can change
//! only the bytes of the edited game.

mod clean_path;
mod error;
mod find_place;
mod list_games;
mod read_file;
mod read_text;
mod store_path;
#[cfg(test)]
mod tests;
mod write_order;

pub use clean_path::clean_canonical_path;
pub use error::LocateGameError;
pub(crate) use find_place::{Located, locate_game, replacement_key};
pub use list_games::{FilePlace, GameKey, GameSummary, OpenedFile, OpenedGame};
pub use read_file::{FileStamp, FileText};
pub use read_text::{LineEnding, TextEncoding, encode_text, normalize_line_endings};
pub(crate) use store_path::{deserialize_path, deserialize_paths, serialize_path, serialize_paths};
pub use write_order::WriteOrder;

use std::path::{Path, PathBuf};

use kingfisher_domain::edit_tree::Revision;

/// Rewrites a path that equals `from` or lies below it to point below `to`.
pub(crate) fn remap_path(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    if path == from {
        return Some(to.to_path_buf());
    }
    path.strip_prefix(from).ok().map(|rest| to.join(rest))
}

/// A finished save as seen by tabs: content revision, place and write order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedUpdate {
    /// Content revision the save captured.
    pub revision: Revision,
    /// New place of the game in its file.
    pub place: FilePlace,
    /// Order of this write among writes of the file.
    pub order: WriteOrder,
}

/// A file problem found when restoring or checking a tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabIssue {
    /// The file exists but has different content than when the tab was saved.
    FileChanged {
        /// Path of the game file.
        path: PathBuf,
    },
    /// The game file no longer exists.
    FileMissing {
        /// Path of the vanished game file.
        path: PathBuf,
    },
    /// The game file could not be inspected.
    FileUnreadable {
        /// Path that could not be read.
        path: PathBuf,
    },
}
