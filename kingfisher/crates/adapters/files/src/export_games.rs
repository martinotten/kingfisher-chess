//! Atomic PGN file targets for database exports.

use std::io;
use std::path::{Path, PathBuf};

use kingfisher_app::export_games::{ExportGamesError, ExportTargetPort, PgnWriter};

use crate::write_atomically::{Expected, StreamingAtomicFile, WriteError, open_atomic};

/// Writes an exported PGN file through the shared atomic writer.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileExportTarget;

impl FileExportTarget {
    /// Creates a file export target.
    pub fn new() -> Self {
        Self
    }
}

impl ExportTargetPort for FileExportTarget {
    fn open_writer(&self, target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
        if !target.file_name().is_some_and(|name| !name.is_empty()) {
            return Err(ExportGamesError::InvalidTarget);
        }
        let atomic =
            open_atomic(target, Expected::Any).map_err(|error| map_write_error(target, error))?;
        Ok(Box::new(FilePgnWriter {
            target: target.to_path_buf(),
            atomic: Some(atomic),
        }))
    }

    fn discard(&self, target: &Path) {
        // A file left behind is replaced by the next export to the same place.
        let _removed = std::fs::remove_file(target);
    }
}

struct FilePgnWriter {
    target: PathBuf,
    atomic: Option<StreamingAtomicFile>,
}

impl PgnWriter for FilePgnWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ExportGamesError> {
        let atomic = self
            .atomic
            .as_mut()
            .ok_or_else(|| ExportGamesError::Failed("the export writer is closed".to_owned()))?;
        atomic
            .write_all(bytes)
            .map_err(|error| map_write_error(&self.target, error))
    }

    fn commit(mut self: Box<Self>) -> Result<(), ExportGamesError> {
        let atomic = self
            .atomic
            .take()
            .ok_or_else(|| ExportGamesError::Failed("the export writer is closed".to_owned()))?;
        atomic
            .commit()
            .map(|_| ())
            .map_err(|error| map_write_error(&self.target, error))
    }

    /// Dropping the writer removes what was written so far.
    fn abort(self: Box<Self>) {}
}

fn map_write_error(path: &Path, error: WriteError) -> ExportGamesError {
    match error {
        WriteError::ReadOnly => ExportGamesError::TargetReadOnly(path.to_path_buf()),
        WriteError::Io(error) => map_io_error(path, &error),
        other => ExportGamesError::Failed(other.to_string()),
    }
}

fn map_io_error(path: &Path, error: &io::Error) -> ExportGamesError {
    let path = path.to_path_buf();
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            ExportGamesError::DiskFull(path)
        }
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            ExportGamesError::ReadOnlyFolder(path)
        }
        _ => ExportGamesError::Failed(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn write_chunks(target: &Path, chunks: &[&[u8]]) -> Result<(), ExportGamesError> {
        let mut writer = FileExportTarget::new().open_writer(target)?;
        for chunk in chunks {
            writer.write_all(chunk)?;
        }
        writer.commit()
    }

    #[test]
    fn streaming_writer_replaces_and_aborts_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pgn");
        write_chunks(&target, &[b"old"]).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"old");
        write_chunks(&target, &[b"new ", b"content"]).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new content");
        let mut writer = FileExportTarget::new().open_writer(&target).unwrap();
        writer.write_all(b"partial").unwrap();
        writer.abort();
        assert_eq!(fs::read(&target).unwrap(), b"new content");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let mut dropped = FileExportTarget::new().open_writer(&target).unwrap();
        dropped.write_all(b"partial").unwrap();
        drop(dropped);
        assert_eq!(fs::read(&target).unwrap(), b"new content");
        FileExportTarget::new().discard(&target);
        assert!(!target.exists());
        FileExportTarget::new().discard(&target);
    }

    #[test]
    fn streaming_writer_follows_symlinks_and_keeps_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.pgn");
        fs::write(&real, b"old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("link.pgn");
        symlink("real.pgn", &link).unwrap();
        write_chunks(&link, &[b"new"]).unwrap();
        assert_eq!(fs::read(&real).unwrap(), b"new");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn a_full_disk_and_a_locked_folder_are_told_apart() {
        let path = Path::new("/games/out.pgn");
        let mapped = |kind: io::ErrorKind| map_io_error(path, &kind.into());
        for kind in [io::ErrorKind::StorageFull, io::ErrorKind::QuotaExceeded] {
            assert_eq!(mapped(kind), ExportGamesError::DiskFull(path.into()));
        }
        for kind in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::ReadOnlyFilesystem,
        ] {
            assert_eq!(mapped(kind), ExportGamesError::ReadOnlyFolder(path.into()));
        }
        assert!(matches!(
            mapped(io::ErrorKind::TimedOut),
            ExportGamesError::Failed(_)
        ));
    }

    #[test]
    fn streaming_writer_maps_target_and_place_errors() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("readonly.pgn");
        fs::write(&target, b"old").unwrap();
        let original = fs::metadata(&target).unwrap().permissions();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o444)).unwrap();
        let result = FileExportTarget::new().open_writer(&target);
        fs::set_permissions(&target, original).unwrap();
        assert!(matches!(result, Err(ExportGamesError::TargetReadOnly(_))));
        assert!(matches!(
            FileExportTarget::new().open_writer(Path::new("")),
            Err(ExportGamesError::InvalidTarget)
        ));
        let missing = dir.path().join("missing").join("out.pgn");
        let error = FileExportTarget::new().open_writer(&missing).err().unwrap();
        assert!(matches!(error, ExportGamesError::Failed(_)));
        assert!(!error.to_string().is_empty());
        let folder_as_parent = dir.path().join("file");
        fs::write(&folder_as_parent, b"x").unwrap();
        assert!(matches!(
            FileExportTarget::new().open_writer(&folder_as_parent.join("out.pgn")),
            Err(ExportGamesError::Failed(_))
        ));
    }
}
