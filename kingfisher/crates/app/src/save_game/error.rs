//! Failures and user decisions of saving a game.

use std::io;
use std::path::PathBuf;

/// Why a save did not finish, or a question the user has to answer.
#[derive(Debug, thiserror::Error)]
pub enum SaveGameError {
    /// The file changed elsewhere, vanished, or its stamp no longer matches.
    #[error("the file changed elsewhere: {}", .0.display())]
    ChangedElsewhere(PathBuf),
    /// The target file is read-only.
    #[error("the file is read-only: {}", .0.display())]
    ReadOnly(PathBuf),
    /// Save-as refuses to replace an existing file until the user agrees.
    #[error("the file already exists: {}", .0.display())]
    AlreadyExists(PathBuf),
    /// The file is UTF-16 and cannot be edited in place safely.
    #[error("the file uses UTF-16 and cannot be saved in place: {}", .0.display())]
    EncodingUnsupported(PathBuf),
    /// The file's encoding cannot represent this character.
    #[error("character {character:?} cannot be represented in {}", .path.display())]
    UnrepresentableCharacter {
        /// File that cannot represent the character.
        path: PathBuf,
        /// The offending character.
        character: char,
    },
    /// Two identical games are equally near the remembered place.
    #[error("game {index} in {} cannot be identified uniquely", .path.display())]
    AmbiguousGame {
        /// File containing the ambiguous games.
        path: PathBuf,
        /// Remembered zero-based index.
        index: usize,
    },
    /// The game is no longer in the file.
    #[error("game {index} was not found in {}", .path.display())]
    GameMissing {
        /// File that should contain the game.
        path: PathBuf,
        /// Remembered zero-based index.
        index: usize,
    },
    /// Reading or writing the file failed.
    #[error("could not access {}: {source}", .path.display())]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
}

impl SavedGame {
    /// The update tabs apply to their game and to every tab of the file.
    pub fn update(&self) -> crate::locate_game::SavedUpdate {
        crate::locate_game::SavedUpdate {
            revision: self.revision,
            place: self.place.clone(),
            order: self.order,
        }
    }
}

impl SaveGameError {
    /// Whether this is an answer the user can resolve instead of a failure.
    pub const fn needs_decision(&self) -> bool {
        !matches!(self, Self::Io { .. })
    }
}

/// A saved game and its new place on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedGame {
    /// Content revision that was written.
    pub revision: kingfisher_domain::edit_tree::Revision,
    /// New place of the game in the file.
    pub place: crate::locate_game::FilePlace,
    /// Order of this write among the writes of the file.
    pub order: crate::locate_game::WriteOrder,
}

/// Result of a save attempt.
#[derive(Debug)]
pub enum SaveOutcome {
    /// The file was written atomically.
    Saved(SavedGame),
    /// The user has to answer a conflict or limitation.
    NeedsDecision(SaveGameError),
}

/// What closing a tab or the window should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDecision {
    /// Nothing unsaved remains; close immediately.
    Close,
    /// Ask the user to save, discard or cancel.
    AskToSave,
}

/// Decides whether closing a tab with this unsaved state needs a question.
pub const fn decide_closing(has_unsaved: bool) -> CloseDecision {
    if has_unsaved {
        CloseDecision::AskToSave
    } else {
        CloseDecision::Close
    }
}
