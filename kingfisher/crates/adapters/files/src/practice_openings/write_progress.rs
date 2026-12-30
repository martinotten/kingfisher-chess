//! Writes repertoire progress atomically into the profile folder.

use std::fs;
use std::io;
use std::path::Path;

use kingfisher_app::practice_openings::{PracticeError, RepertoireProgress};

use crate::write_atomically::{Expected, WriteError, write_atomically};

use super::FilePracticeStore;
use super::encode_file::{encode, progress_path};

pub(super) fn save(
    store: &FilePracticeStore,
    path: &Path,
    pgn: &str,
    progress: &RepertoireProgress,
) -> Result<(), PracticeError> {
    let _guard = store.lock();
    fs::create_dir_all(&store.profile_dir).map_err(|source| PracticeError::Write {
        path: store.profile_dir.clone(),
        source,
    })?;
    let target = progress_path(&store.profile_dir, path);
    let bytes = encode(path, pgn, progress)?;
    write_atomically(&target, &bytes, Expected::Any)
        .map(|_| ())
        .map_err(|error| map_write_error(&target, error))
}

fn map_write_error(path: &Path, error: WriteError) -> PracticeError {
    match error {
        WriteError::ReadOnly => PracticeError::ReadOnly(path.to_path_buf()),
        WriteError::Io(source) => PracticeError::Write {
            path: path.to_path_buf(),
            source,
        },
        other => PracticeError::Write {
            path: path.to_path_buf(),
            source: io::Error::other(other.to_string()),
        },
    }
}
