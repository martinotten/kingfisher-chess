//! The blocking file port used by saving.

use std::path::{Path, PathBuf};

use crate::locate_game::FileStamp;

use super::error::SaveGameError;

/// What the target file is expected to look like when the plan is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanExpectation {
    /// The target must not exist before the write.
    CreateNew,
    /// The target must still have exactly this stamp before the write.
    Replace {
        /// Stamp the file had when the plan was built.
        expected: FileStamp,
    },
}

/// A completely decided write handed to the save port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavePlan {
    /// Path to write.
    pub path: PathBuf,
    /// Exact bytes to write.
    pub bytes: Vec<u8>,
    /// Precondition checked immediately before the atomic rename.
    pub expectation: PlanExpectation,
}

/// Bytes and stamp read from a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadFile {
    /// Raw file bytes.
    pub bytes: Vec<u8>,
    /// Identity of those bytes.
    pub stamp: FileStamp,
}

/// Result of writing a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenFile {
    /// Resolved path of the written file.
    pub path: PathBuf,
    /// Identity of the new bytes.
    pub stamp: FileStamp,
}

/// Reads and atomically writes save files.
pub trait SaveFilePort: Send + Sync {
    /// Reads the file, returning `None` when it does not exist.
    ///
    /// # Errors
    ///
    /// Returns a typed [`SaveGameError`] for non-missing read failures.
    fn read_file(&self, path: &Path) -> Result<Option<ReadFile>, SaveGameError>;

    /// Writes the plan atomically after checking its expectation.
    ///
    /// # Errors
    ///
    /// Returns [`SaveGameError::ChangedElsewhere`], [`SaveGameError::AlreadyExists`],
    /// [`SaveGameError::ReadOnly`] or [`SaveGameError::Io`].
    fn write_file(&self, plan: &SavePlan) -> Result<WrittenFile, SaveGameError>;
}
