//! File system storage for repertoires and their practice progress.

mod encode_file;
mod move_aside;
mod read_progress;
mod write_progress;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use kingfisher_app::practice_openings::{
    PositionKey, PracticeError, PracticeStore, ProgressLoad, RepertoireProgress,
};
use kingfisher_domain::parse_pgn::decode_text;

/// Stores progress files atomically inside one profile folder.
pub struct FilePracticeStore {
    pub(super) profile_dir: PathBuf,
    lock: Mutex<()>,
}

impl FilePracticeStore {
    /// Creates a store for progress files inside `profile_dir`.
    pub fn new(profile_dir: impl Into<PathBuf>) -> Self {
        Self {
            profile_dir: profile_dir.into(),
            lock: Mutex::new(()),
        }
    }

    /// The profile folder holding the progress files.
    pub fn profile_dir(&self) -> &Path {
        &self.profile_dir
    }

    /// The progress file path for a repertoire at `repertoire`.
    pub fn progress_path(&self, repertoire: &Path) -> PathBuf {
        encode_file::progress_path(&self.profile_dir, repertoire)
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, ()> {
        match self.lock.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl PracticeStore for FilePracticeStore {
    fn read_repertoire(&self, path: &Path) -> Result<String, PracticeError> {
        let bytes = fs::read(path).map_err(|source| PracticeError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(decode_text(&bytes))
    }

    fn load_progress(
        &self,
        path: &Path,
        pgn: &str,
        keys: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        read_progress::load(self, path, pgn, keys)
    }

    fn save_progress(
        &self,
        path: &Path,
        pgn: &str,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        write_progress::save(self, path, pgn, progress)
    }
}
