//! One atomically written session file per puzzle database in the profile.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kingfisher_app::solve_puzzles::{PuzzleSessionPort, SolvePuzzlesError};
use sha2::{Digest, Sha256};

use crate::write_atomically::{Expected, write_atomically};

const SESSION_DIRECTORY: &str = "puzzle-sessions";

/// Stores puzzle sessions under `<profile>/puzzle-sessions/<hash>.json`.
#[derive(Clone, Debug)]
pub struct PuzzleSessionFiles {
    directory: PathBuf,
}

impl PuzzleSessionFiles {
    /// Creates a session store inside `profile_dir`.
    pub fn new(profile_dir: &Path) -> Self {
        Self {
            directory: profile_dir.join(SESSION_DIRECTORY),
        }
    }

    /// The directory holding the session files.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The session file path for `database`.
    pub fn session_path(&self, database: &Path) -> PathBuf {
        let identity = identity_path(database);
        let digest = Sha256::digest(identity.to_string_lossy().as_bytes());
        let mut name = String::with_capacity(40);
        for byte in digest.iter().take(16) {
            let _ = write!(name, "{byte:02x}");
        }
        name.push_str(".json");
        self.directory.join(name)
    }

    fn backup_path(&self, path: &Path) -> PathBuf {
        let parent = path.parent().unwrap_or(Path::new("."));
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("session.json");
        let mut number = 1_u64;
        loop {
            let candidate = parent.join(format!("{name}.unreadable-{number}"));
            if fs::symlink_metadata(&candidate).is_err() {
                return candidate;
            }
            number = number.wrapping_add(1);
        }
    }
}

impl PuzzleSessionPort for PuzzleSessionFiles {
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        let path = self.session_path(database);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SolvePuzzlesError::SessionStorage(path)),
        }
    }

    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
        let path = self.session_path(database);
        let backup = self.backup_path(&path);
        fs::rename(&path, &backup)
            .map(|()| backup)
            .map_err(|_| SolvePuzzlesError::SessionStorage(path))
    }

    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
        let path = self.session_path(database);
        fs::create_dir_all(&self.directory)
            .map_err(|_| SolvePuzzlesError::SessionStorage(path.clone()))?;
        write_atomically(&path, bytes, Expected::Any)
            .map(|_| ())
            .map_err(|_| SolvePuzzlesError::SessionStorage(path))
    }

    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        let path = self.session_path(database);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(SolvePuzzlesError::SessionStorage(path)),
        }
    }
}

fn identity_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|current| current.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests;
