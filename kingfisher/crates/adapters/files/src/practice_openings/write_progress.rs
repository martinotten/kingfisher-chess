//! Writes repertoire progress atomically into the profile folder.

use std::fs;
use std::io;
use std::path::Path;

use kingfisher_app::practice_openings::{PracticeError, RepertoireProgress, RepertoireRef};

use crate::write_atomically::{Expected, WriteError, write_atomically};

use super::FilePracticeStore;
use super::encode_file::{Decoded, decode, encode, progress_path};

pub(super) fn save(
    store: &FilePracticeStore,
    repertoire: RepertoireRef<'_>,
    progress: &RepertoireProgress,
) -> Result<(), PracticeError> {
    let _guard = store.lock();
    let target = progress_path(&store.profile_dir, repertoire.path, repertoire.color);
    if let Ok(bytes) = fs::read(&target)
        && let Decoded::Newer(_) = decode(&bytes)
    {
        return Ok(());
    }
    fs::create_dir_all(&store.profile_dir).map_err(|source| PracticeError::Write {
        path: store.profile_dir.clone(),
        source,
    })?;
    let bytes = encode(repertoire, progress)?;
    write_atomically(&target, &bytes, Expected::Any)
        .map(|_| ())
        .map_err(|error| map_write_error(&target, error))
}

fn map_write_error(path: &Path, error: WriteError) -> PracticeError {
    match error {
        WriteError::ReadOnly => PracticeError::ReadOnly(path.to_path_buf()),
        other => PracticeError::Write {
            path: path.to_path_buf(),
            source: io::Error::other(other),
        },
    }
}
