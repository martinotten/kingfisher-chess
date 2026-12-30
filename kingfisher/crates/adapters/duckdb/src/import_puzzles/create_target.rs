//! Creates and publishes the new puzzle database without overwriting.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use kingfisher_app::import_puzzles::ImportPuzzlesError;

use super::describe_schema::{map_io_error, map_open_error};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
const MAX_ATTEMPTS: usize = 1024;

/// A temporary database file that removes itself unless published.
pub(crate) struct TargetFile {
    path: PathBuf,
    target: PathBuf,
}

impl TargetFile {
    /// Checks the target path and reserves a temporary file next to it.
    pub(crate) fn prepare(target: &Path) -> Result<Self, ImportPuzzlesError> {
        if !target.file_name().is_some_and(|name| !name.is_empty()) {
            return Err(ImportPuzzlesError::InvalidTarget);
        }
        let parent = target
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        inspect_parent(parent, target)?;
        let path = reserve_temp(parent, target)?;
        Ok(Self {
            path,
            target: target.to_path_buf(),
        })
    }

    /// Path of the temporary database being written.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Makes the temporary file visible under the target name, never replacing
    /// an existing target.
    pub(crate) fn publish(self) -> Result<(), ImportPuzzlesError> {
        let file = File::open(&self.path).map_err(|error| map_io_error(&self.target, &error))?;
        file.sync_all()
            .map_err(|error| map_io_error(&self.target, &error))?;
        drop(file);
        match fs::hard_link(&self.path, &self.target) {
            Ok(()) => {
                let _synced = sync_directory(&self.target);
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(ImportPuzzlesError::AlreadyExists(self.target.clone()))
            }
            Err(_) => publish_by_copy(&self.path, &self.target),
        }
    }
}

fn inspect_parent(parent: &Path, target: &Path) -> Result<(), ImportPuzzlesError> {
    let metadata = match fs::metadata(parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ImportPuzzlesError::MissingFolder(parent.to_path_buf()));
        }
        Err(error) => return Err(map_io_error(target, &error)),
    };
    if !metadata.is_dir() {
        return Err(ImportPuzzlesError::MissingFolder(parent.to_path_buf()));
    }
    match fs::symlink_metadata(target) {
        Ok(_) => Err(ImportPuzzlesError::AlreadyExists(target.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(map_io_error(target, &error)),
    }
}

fn reserve_temp(parent: &Path, target: &Path) -> Result<PathBuf, ImportPuzzlesError> {
    let base = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("puzzles");
    for _ in 0..MAX_ATTEMPTS {
        let count = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".{base}.{}.{count}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                drop(file);
                let _removed = fs::remove_file(&path);
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(map_open_error(target, &error)),
        }
    }
    Err(ImportPuzzlesError::DatabaseFailed(
        "could not reserve a temporary database name".to_owned(),
    ))
}

pub(super) fn publish_by_copy(temp: &Path, target: &Path) -> Result<(), ImportPuzzlesError> {
    let mut source = File::open(temp).map_err(|error| map_io_error(target, &error))?;
    let mut destination = match OpenOptions::new().write(true).create_new(true).open(target) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(ImportPuzzlesError::AlreadyExists(target.to_path_buf()));
        }
        Err(error) => return Err(map_io_error(target, &error)),
    };
    let copied =
        copy_and_sync(&mut source, &mut destination).map_err(|error| map_io_error(target, &error));
    if let Err(error) = copied {
        drop(destination);
        let _removed = fs::remove_file(target);
        return Err(error);
    }
    let _synced = sync_directory(target);
    Ok(())
}

pub(super) fn copy_and_sync(source: &mut File, destination: &mut File) -> io::Result<()> {
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = source.read(&mut buffer)?;
        if count == 0 {
            return destination.sync_all();
        }
        destination.write_all(buffer.get(..count).unwrap_or_default())?;
    }
}

pub(super) fn sync_directory(target: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let parent = target.parent().unwrap_or(Path::new("."));
        File::open(parent)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = target;
        Ok(())
    }
}

impl Drop for TargetFile {
    fn drop(&mut self) {
        let _removed = fs::remove_file(&self.path);
        let mut wal = self.path.as_os_str().to_os_string();
        wal.push(".wal");
        let _removed_wal = fs::remove_file(PathBuf::from(wal));
    }
}
