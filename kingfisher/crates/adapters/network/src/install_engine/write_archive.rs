//! Archive sink that writes downloaded bytes into a local file.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use kingfisher_app::install_engine::{ArchiveSink, EngineError};

/// Writes chunks to a file and creates its parent folders first.
pub struct ArchiveFileSink {
    file: Mutex<File>,
}

impl ArchiveFileSink {
    /// Creates or truncates the archive file at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Storage`] when the file cannot be created.
    pub fn create(path: &Path) -> Result<Self, EngineError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|_| EngineError::Storage)?;
        }
        let file = File::create(path).map_err(|_| EngineError::Storage)?;
        Ok(Self {
            file: Mutex::new(file),
        })
    }
}

impl ArchiveSink for ArchiveFileSink {
    fn write(&self, chunk: &[u8]) -> Result<(), EngineError> {
        let mut file = self
            .file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        file.write_all(chunk).map_err(|_| EngineError::Storage)
    }
}
