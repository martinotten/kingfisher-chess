//! The file port used to load repertoires and store their progress.

use std::path::{Path, PathBuf};

use shakmaty::{Chess, Color};

use super::error::PracticeError;
use super::schedule_progress::RepertoireProgress;

/// Version of the stored progress format.
pub const PROGRESS_VERSION: u64 = 1;

/// Something the user should be told after opening progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PracticeNotice {
    /// The progress file could not be read and was kept aside.
    UnreadableFile {
        /// Path of the original progress file.
        path: PathBuf,
        /// Path of the renamed backup file.
        backup: PathBuf,
    },
    /// The progress file was written by a newer version and stays untouched.
    NewerVersion {
        /// Path of the progress file.
        path: PathBuf,
        /// Version number found in the file.
        version: u64,
    },
}

/// The loaded progress together with any notice about the file.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressLoad {
    /// Stored progress; empty when the file was missing or unreadable.
    pub progress: RepertoireProgress,
    /// Notice about an unreadable or newer file.
    pub notice: Option<PracticeNotice>,
}

impl ProgressLoad {
    /// Whether the progress may be written back to storage.
    pub fn is_writable(&self) -> bool {
        !matches!(self.notice, Some(PracticeNotice::NewerVersion { .. }))
    }
}

/// One repertoire file: its path, decoded PGN and trained colour.
#[derive(Clone, Copy, Debug)]
pub struct RepertoireRef<'a> {
    /// Path of the PGN file.
    pub path: &'a Path,
    /// Decoded PGN text.
    pub pgn: &'a str,
    /// Colour the repertoire trains.
    pub color: Color,
}

/// Reads a repertoire PGN and stores its progress outside the PGN.
pub trait PracticeStore: Send + Sync {
    /// Reads and decodes the repertoire PGN text at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError::Read`] when the file cannot be read.
    fn read_repertoire(&self, path: &Path) -> Result<String, PracticeError>;

    /// Loads progress for `repertoire` and its current card `keys`.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError`] for file system or backup failures.
    fn load_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        keys: &[super::read_repertoire::PositionKey],
    ) -> Result<ProgressLoad, PracticeError>;

    /// Replaces the stored progress for `repertoire`.
    ///
    /// # Errors
    ///
    /// Returns [`PracticeError`] when the progress cannot be encoded or written.
    fn save_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError>;
}

/// Moves played from a position, with how often they were played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayedMove {
    /// SAN of the move played.
    pub san: String,
    /// Number of games in which it was played.
    pub games: u64,
}

/// Delivers how often moves were played from a position.
pub trait MovePopularity: Send + Sync {
    /// Replies played from `position`, most common first.
    fn replies(&self, position: &Chess) -> Vec<PlayedMove>;
}
