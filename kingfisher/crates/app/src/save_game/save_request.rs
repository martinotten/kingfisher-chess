//! What the caller asks save_game to do.

use std::path::PathBuf;

use kingfisher_domain::edit_tree::Revision;

use crate::open_game::FilePlace;

/// How to treat a file that changed since it was opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Return [`super::SaveGameError::ChangedElsewhere`] instead of writing.
    #[default]
    Stop,
    /// Write over a file that changed elsewhere.
    OverwriteChanged,
}

/// How save-as treats an existing destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExistingTarget {
    /// Refuse an existing destination and report it as a conflict.
    Refuse,
    /// Replace an existing destination atomically.
    Replace,
}

/// Where a save writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTarget {
    /// Replace the game at its place inside its file.
    InPlace {
        /// Place of the game when it was opened or last saved.
        place: FilePlace,
    },
    /// Write the game as a single-game file.
    SaveAs {
        /// Destination path.
        path: PathBuf,
        /// What to do when the destination exists.
        existing: ExistingTarget,
    },
    /// Append the game to an existing file (or create it).
    Append {
        /// Destination path.
        path: PathBuf,
    },
}

/// One save request with the content snapshot taken at one revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveRequest {
    /// Where to write.
    pub target: SaveTarget,
    /// PGN text of the game at `revision`.
    pub pgn: String,
    /// Content revision this snapshot belongs to.
    pub revision: Revision,
    /// Whether a foreign change may be overwritten.
    pub conflict: ConflictPolicy,
}

impl SaveRequest {
    /// Saves `pgn` back into the game's file.
    pub fn in_place(place: FilePlace, pgn: String, revision: Revision) -> Self {
        Self {
            target: SaveTarget::InPlace { place },
            pgn,
            revision,
            conflict: ConflictPolicy::Stop,
        }
    }

    /// Saves `pgn` as a single-game file, refusing an existing destination.
    pub fn save_as(path: PathBuf, pgn: String, revision: Revision) -> Self {
        Self {
            target: SaveTarget::SaveAs {
                path,
                existing: ExistingTarget::Refuse,
            },
            pgn,
            revision,
            conflict: ConflictPolicy::Stop,
        }
    }

    /// Appends `pgn` to `path`.
    pub fn append(path: PathBuf, pgn: String, revision: Revision) -> Self {
        Self {
            target: SaveTarget::Append { path },
            pgn,
            revision,
            conflict: ConflictPolicy::Stop,
        }
    }

    /// Allows overwriting a file that changed elsewhere.
    pub fn overwrite_changed(mut self) -> Self {
        self.conflict = ConflictPolicy::OverwriteChanged;
        self
    }

    /// Chooses how save-as treats an existing destination.
    pub fn with_existing(mut self, existing: ExistingTarget) -> Self {
        if let SaveTarget::SaveAs { existing: slot, .. } = &mut self.target {
            *slot = existing;
        }
        self
    }
}
