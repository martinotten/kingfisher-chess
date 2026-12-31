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
    PositionKey, PracticeError, PracticeStore, ProgressLoad, RepertoireProgress, RepertoireRef,
};
use kingfisher_domain::parse_pgn::decode_text;
use shakmaty::Color;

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

    /// The progress file path for a repertoire at `path` and `color`.
    pub fn progress_path(&self, path: &Path, color: Color) -> PathBuf {
        encode_file::progress_path(&self.profile_dir, path, color)
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, ()> {
        self.lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
        repertoire: RepertoireRef<'_>,
        keys: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        read_progress::load(self, repertoire, keys)
    }

    fn save_progress(
        &self,
        repertoire: RepertoireRef<'_>,
        progress: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        write_progress::save(self, repertoire, progress)
    }
}
