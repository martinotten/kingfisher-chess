//! Writes a PGN file to a temporary sibling and publishes it atomically.

use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use kingfisher_app::export_games::{ExportGamesError, PgnWriter};

use crate::open_database::OpenError;
use crate::open_database::check_source::map_io;

const MAX_SYMLINKS: usize = 64;
const MAX_TEMP_ATTEMPTS: usize = 1024;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Opens a writer that only publishes on commit and removes its temporary
/// file on abort or drop.
pub(crate) fn open_writer(target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
    if !target.file_name().is_some_and(|name| !name.is_empty()) {
        return Err(ExportGamesError::InvalidTarget);
    }
    let resolved = resolve_target(target)?;
    let parent = resolved
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    check_parent(parent, target)?;
    let permissions = inspect_target(&resolved, target)?;
    let (temp_path, file) = create_temp(parent, &resolved, target)?;
    let temp = TempFile::new(temp_path);
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)
            .map_err(|error| map_io_error(target, &error))?;
    }
    let writer = AtomicWriter {
        target: resolved,
        file: Some(BufWriter::new(file)),
        temp: Some(temp),
    };
    Ok(Box::new(writer))
}

struct AtomicWriter {
    target: PathBuf,
    file: Option<BufWriter<File>>,
    temp: Option<TempFile>,
}

impl PgnWriter for AtomicWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ExportGamesError> {
        match self.file.as_mut() {
            Some(file) => file
                .write_all(bytes)
                .map_err(|error| map_io_error(&self.target, &error)),
            None => Err(ExportGamesError::Failed(
                "export file could not be written".to_owned(),
            )),
        }
    }

    fn commit(mut self: Box<Self>) -> Result<(), ExportGamesError> {
        let Some(mut file) = self.file.take() else {
            return Err(ExportGamesError::Failed(
                "export file could not be written".to_owned(),
            ));
        };
        file.flush()
            .map_err(|error| map_io_error(&self.target, &error))?;
        let inner = file
            .into_inner()
            .map_err(|error| map_io_error(&self.target, &error.into_error()))?;
        inner
            .metadata()
            .map_err(|error| map_io_error(&self.target, &error))?;
        inner
            .sync_all()
            .map_err(|error| map_io_error(&self.target, &error))?;
        drop(inner);
        let Some(temp) = self.temp.take() else {
            return Err(ExportGamesError::Failed(
                "export file could not be written".to_owned(),
            ));
        };
        fs::rename(&temp.path, &self.target).map_err(|error| map_io_error(&self.target, &error))?;
        temp.keep();
        let parent = self
            .target
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let _synced = sync_directory(parent);
        Ok(())
    }

    fn abort(mut self: Box<Self>) {
        self.file = None;
        self.temp = None;
    }
}

impl Drop for AtomicWriter {
    fn drop(&mut self) {
        self.file = None;
        self.temp = None;
    }
}

fn resolve_target(path: &Path) -> Result<PathBuf, ExportGamesError> {
    let mut current = path.to_path_buf();
    for _ in 0..MAX_SYMLINKS {
        let Ok(metadata) = fs::symlink_metadata(&current) else {
            return Ok(current);
        };
        if !metadata.file_type().is_symlink() {
            return Ok(current);
        }
        let link = fs::read_link(&current).map_err(|error| map_io_error(path, &error))?;
        current = resolve_link(&current, link);
    }
    Err(ExportGamesError::Failed(
        "export file could not be written".to_owned(),
    ))
}

fn resolve_link(link_path: &Path, target: PathBuf) -> PathBuf {
    if target.is_absolute() {
        return target;
    }
    let parent = link_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    parent.join(target)
}

fn check_parent(parent: &Path, target: &Path) -> Result<(), ExportGamesError> {
    let metadata = fs::metadata(parent).map_err(|error| map_io_error(target, &error))?;
    if !metadata.is_dir() {
        return Err(ExportGamesError::Failed(
            "export file could not be written".to_owned(),
        ));
    }
    Ok(())
}

fn inspect_target(target: &Path, display: &Path) -> Result<Option<Permissions>, ExportGamesError> {
    match fs::metadata(target) {
        Ok(metadata) => inspect_existing(&metadata, display),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(map_io_error(display, &error)),
    }
}

fn inspect_existing(
    metadata: &Metadata,
    display: &Path,
) -> Result<Option<Permissions>, ExportGamesError> {
    if !metadata.is_file() {
        return Err(ExportGamesError::Failed(
            "export file could not be written".to_owned(),
        ));
    }
    if metadata.permissions().readonly() {
        return Err(ExportGamesError::TargetReadOnly(display.to_path_buf()));
    }
    Ok(Some(metadata.permissions()))
}

fn create_temp(
    parent: &Path,
    target: &Path,
    display: &Path,
) -> Result<(PathBuf, File), ExportGamesError> {
    let base = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let count = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let name = format!(".{base}.{}.{count}.tmp", std::process::id());
        let path = parent.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(map_io_error(display, &error)),
        }
    }
    Err(ExportGamesError::Failed(
        "export file could not be written".to_owned(),
    ))
}

fn map_io_error(target: &Path, error: &io::Error) -> ExportGamesError {
    match map_io(target, error) {
        OpenError::DiskFull(_) => ExportGamesError::DiskFull(target.to_path_buf()),
        OpenError::ReadOnlyFolder(_) => ExportGamesError::ReadOnlyFolder(target.to_path_buf()),
        _ => ExportGamesError::Failed("export file could not be written".to_owned()),
    }
}

fn sync_directory(parent: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(parent)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = parent;
        Ok(())
    }
}

struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl TempFile {
    fn new(path: PathBuf) -> Self {
        Self { path, keep: false }
    }

    fn keep(mut self) {
        self.keep = true;
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _removed = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_writer(target: &Path, temp: Option<TempFile>) -> Box<dyn PgnWriter> {
        Box::new(AtomicWriter {
            target: target.to_path_buf(),
            file: None,
            temp,
        })
    }

    #[test]
    fn a_writer_without_a_file_reports_failed() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pgn");
        let mut writer = temp_writer(&target, None);
        assert!(matches!(
            writer.write_all(b"x"),
            Err(ExportGamesError::Failed(_))
        ));
        assert!(matches!(writer.commit(), Err(ExportGamesError::Failed(_))));
        let writer = temp_writer(&target, None);
        writer.abort();
    }

    #[test]
    fn a_commit_without_a_temporary_file_reports_failed() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pgn");
        let temporary = dir.path().join("temp.pgn");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .unwrap();
        let writer = Box::new(AtomicWriter {
            target: target.clone(),
            file: Some(BufWriter::new(file)),
            temp: None,
        });
        assert!(matches!(writer.commit(), Err(ExportGamesError::Failed(_))));
        assert!(!target.exists());
        let _removed = fs::remove_file(&temporary);
    }

    #[test]
    fn io_errors_map_to_disk_full_read_only_or_failed() {
        let target = Path::new("/tmp/out.pgn");
        assert_eq!(
            map_io_error(target, &io::Error::from_raw_os_error(28)),
            ExportGamesError::DiskFull(target.to_path_buf())
        );
        assert_eq!(
            map_io_error(target, &io::Error::from_raw_os_error(13)),
            ExportGamesError::ReadOnlyFolder(target.to_path_buf())
        );
        assert_eq!(
            map_io_error(target, &io::Error::other("x")),
            ExportGamesError::Failed("export file could not be written".to_owned())
        );
    }

    #[test]
    fn relative_and_absolute_symlinks_resolve_and_missing_parents_fail() {
        assert_eq!(
            resolve_link(Path::new("dir/link"), PathBuf::from("target")),
            PathBuf::from("dir/target")
        );
        assert_eq!(
            resolve_link(Path::new("dir/link"), PathBuf::from("/abs/target")),
            PathBuf::from("/abs/target")
        );
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing").join("out.pgn");
        assert!(matches!(
            open_writer(&missing),
            Err(ExportGamesError::Failed(_))
        ));
    }

    #[test]
    fn an_open_writer_can_append_through_its_buffer() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pgn");
        let mut writer = open_writer(&target).unwrap();
        writer.write_all(b"one ").unwrap();
        writer.write_all(b"two").unwrap();
        writer.commit().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"one two");
    }

    #[test]
    fn write_and_commit_report_errors_from_a_read_only_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pgn");
        fs::write(&target, b"old").unwrap();
        let readonly = File::open(&target).unwrap();
        let mut writer = Box::new(AtomicWriter {
            target: target.clone(),
            file: Some(BufWriter::with_capacity(0, readonly)),
            temp: None,
        });
        assert!(matches!(
            writer.write_all(b"x"),
            Err(ExportGamesError::Failed(_))
        ));
        writer.file = Some(BufWriter::with_capacity(0, File::open(&target).unwrap()));
        assert!(matches!(writer.commit(), Err(ExportGamesError::Failed(_))));
    }

    #[test]
    fn a_parent_that_is_a_file_and_a_too_long_target_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("file");
        fs::write(&parent, b"x").unwrap();
        assert!(matches!(
            open_writer(&parent.join("out.pgn")),
            Err(ExportGamesError::Failed(_))
        ));
        let long = dir.path().join("a".repeat(300));
        assert!(matches!(
            open_writer(&long),
            Err(ExportGamesError::Failed(_))
        ));
    }

    #[test]
    fn create_temp_retries_an_existing_name_and_reports_missing_parents() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.pgn");
        let count = NEXT_TEMP.load(Ordering::Relaxed);
        let name = format!(".out.pgn.{}.{count}.tmp", std::process::id());
        fs::write(dir.path().join(name), b"x").unwrap();
        let created = create_temp(dir.path(), &target, &target).unwrap();
        assert!(created.0.exists());
        let _removed = fs::remove_file(&created.0);
        assert!(matches!(
            create_temp(&dir.path().join("missing"), &target, &target),
            Err(ExportGamesError::Failed(_))
        ));
    }
}
