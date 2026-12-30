//! Atomic creation of a new DuckDB file.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use duckdb::{Config, Connection};
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabaseRequest, CreatedDatabase,
};
use kingfisher_app::run_jobs::Cancel;

use crate::open_database::OpenError;
use crate::open_database::check_source::{map_engine_error, map_io};
use crate::open_database::store_schema;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Creates the database through a temporary file and links it into place.
pub(crate) fn create(
    request: &CreateDatabaseRequest,
    cancel: &Cancel,
) -> Result<CreatedDatabase, CreateDatabaseError> {
    if cancel.is_cancelled() {
        return Err(CreateDatabaseError::Cancelled);
    }
    let target = &request.target;
    let parent = check_target(target)?;
    let temp = TempFile::new(&parent, target)?;
    write_database(&temp.path, &request.title, &request.description)
        .map_err(|error| map_engine(target, &error))?;
    if cancel.is_cancelled() {
        return Err(CreateDatabaseError::Cancelled);
    }
    publish(&temp.path, target)?;
    Ok(CreatedDatabase {
        path: target.clone(),
        title: request.title.clone(),
        description: request.description.clone(),
    })
}

fn check_target(target: &Path) -> Result<PathBuf, CreateDatabaseError> {
    if !target.file_name().is_some_and(|name| !name.is_empty()) {
        return Err(CreateDatabaseError::InvalidTarget);
    }
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let metadata = match fs::metadata(&parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(CreateDatabaseError::MissingFolder(parent));
        }
        Err(error) => return Err(map_open(target, &map_io(&parent, &error))),
    };
    if !metadata.is_dir() {
        return Err(CreateDatabaseError::MissingFolder(parent));
    }
    match fs::symlink_metadata(target) {
        Ok(_) => return Err(CreateDatabaseError::AlreadyExists(target.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(map_open(target, &map_io(target, &error))),
    }
    Ok(parent)
}

fn write_database(path: &Path, title: &str, description: &str) -> duckdb::Result<()> {
    let config = Config::default().enable_autoload_extension(false)?;
    let connection = Connection::open_with_flags(path, config)?;
    store_schema::create_schema(&connection, title, description)?;
    connection.execute_batch("CHECKPOINT;")?;
    connection.close().map_err(|(_, error)| error)
}

fn publish(temp: &Path, target: &Path) -> Result<(), CreateDatabaseError> {
    let file = File::open(temp).map_err(|error| map_open(target, &map_io(target, &error)))?;
    file.sync_all()
        .map_err(|error| map_open(target, &map_io(target, &error)))?;
    drop(file);
    match fs::hard_link(temp, target) {
        Ok(()) => {
            let _synced = sync_directory(target);
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(CreateDatabaseError::AlreadyExists(target.to_path_buf()))
        }
        Err(_) => {
            copy_without_replacing(temp, target)?;
            let _synced = sync_directory(target);
            Ok(())
        }
    }
}

fn copy_without_replacing(temp: &Path, target: &Path) -> Result<(), CreateDatabaseError> {
    let mut source = File::open(temp).map_err(|error| map_open(target, &map_io(target, &error)))?;
    let mut destination = match OpenOptions::new().write(true).create_new(true).open(target) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(CreateDatabaseError::AlreadyExists(target.to_path_buf()));
        }
        Err(error) => return Err(map_open(target, &map_io(target, &error))),
    };
    let copied = io::copy(&mut source, &mut destination).and_then(|_| destination.sync_all());
    if let Err(error) = copied {
        drop(destination);
        let _removed = fs::remove_file(target);
        return Err(map_open(target, &map_io(target, &error)));
    }
    Ok(())
}

fn map_engine(target: &Path, error: &duckdb::Error) -> CreateDatabaseError {
    map_open(target, &map_engine_error(target, &error.to_string()))
}

fn map_open(target: &Path, error: &OpenError) -> CreateDatabaseError {
    match error {
        OpenError::DiskFull(_) => CreateDatabaseError::DiskFull(target.to_path_buf()),
        OpenError::ReadOnlyFolder(_) => CreateDatabaseError::ReadOnlyFolder(target.to_path_buf()),
        OpenError::NotFound(_) => CreateDatabaseError::MissingFolder(target.to_path_buf()),
        _ => CreateDatabaseError::Failed,
    }
}

fn sync_directory(target: &Path) -> io::Result<()> {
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

struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl TempFile {
    fn new(parent: &Path, target: &Path) -> Result<Self, CreateDatabaseError> {
        Self::with_attempts(parent, target, 1024)
    }

    fn with_attempts(
        parent: &Path,
        target: &Path,
        attempts: u32,
    ) -> Result<Self, CreateDatabaseError> {
        for _ in 0..attempts {
            let count = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let name = temp_name(target, count);
            let path = parent.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    drop(file);
                    let _removed = fs::remove_file(&path);
                    return Ok(Self { path, keep: false });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(map_open(target, &map_io(target, &error))),
            }
        }
        Err(CreateDatabaseError::Failed)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _removed = fs::remove_file(&self.path);
            let mut wal = self.path.as_os_str().to_os_string();
            wal.push(".wal");
            let _removed_wal = fs::remove_file(PathBuf::from(wal));
        }
    }
}

fn temp_name(target: &Path, count: u64) -> String {
    let base = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("database");
    format!(".{base}.{}.{count}.tmp", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_database::OpenError;

    #[test]
    fn map_open_distinguishes_disk_full_read_only_and_missing() {
        let target = Path::new("/tmp/x.duckdb");
        assert_eq!(
            map_open(target, &OpenError::DiskFull(target.to_path_buf())),
            CreateDatabaseError::DiskFull(target.to_path_buf())
        );
        assert_eq!(
            map_open(target, &OpenError::ReadOnlyFolder(target.to_path_buf())),
            CreateDatabaseError::ReadOnlyFolder(target.to_path_buf())
        );
        assert_eq!(
            map_open(target, &OpenError::NotFound(target.to_path_buf())),
            CreateDatabaseError::MissingFolder(target.to_path_buf())
        );
        assert_eq!(
            map_open(
                target,
                &OpenError::Failed(target.to_path_buf(), "detail".into())
            ),
            CreateDatabaseError::Failed
        );
    }

    #[test]
    fn engine_errors_are_mapped_through_the_shared_classifier() {
        let target = Path::new("/tmp/x.duckdb");
        let error = duckdb::Error::InvalidPath(PathBuf::from("plain"));
        assert_eq!(map_engine(target, &error), CreateDatabaseError::Failed);
    }

    #[test]
    fn publishing_refuses_a_target_that_appeared_in_the_meantime() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("temp.duckdb");
        let target = dir.path().join("target.duckdb");
        fs::write(&temp, b"new").unwrap();
        fs::write(&target, b"old").unwrap();
        assert_eq!(
            publish(&temp, &target),
            Err(CreateDatabaseError::AlreadyExists(target.clone()))
        );
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(&temp).unwrap(), b"new");
    }

    #[test]
    fn temporary_files_remove_themselves_unless_kept() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.duckdb");
        let temp = TempFile::new(dir.path(), &target).unwrap();
        fs::write(&temp.path, b"bytes").unwrap();
        let path = temp.path.clone();
        drop(temp);
        assert!(!path.exists());
        let mut temp = TempFile::new(dir.path(), &target).unwrap();
        fs::write(&temp.path, b"bytes").unwrap();
        let path = temp.path.clone();
        temp.keep = true;
        drop(temp);
        assert!(path.exists());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn temporary_names_fall_back_for_a_target_without_a_file_name() {
        assert!(temp_name(Path::new("/"), 7).contains("database"));
        assert!(temp_name(Path::new("/tmp/out.duckdb"), 7).contains("out.duckdb"));
    }

    #[test]
    fn directory_sync_reports_missing_folders() {
        let dir = tempfile::tempdir().unwrap();
        assert!(sync_directory(&dir.path().join("x.duckdb")).is_ok());
        assert!(sync_directory(&dir.path().join("missing").join("x.duckdb")).is_err());
    }

    #[test]
    fn parent_metadata_and_target_metadata_errors_are_mapped() {
        let dir = tempfile::tempdir().unwrap();
        let long = dir.path().join("a".repeat(300));
        assert!(matches!(
            check_target(&long.join("games.duckdb")),
            Err(CreateDatabaseError::Failed)
        ));
        assert!(matches!(
            check_target(&long),
            Err(CreateDatabaseError::Failed)
        ));
    }

    #[test]
    fn publishing_without_hard_links_copies_and_never_replaces() {
        if let Ok(shm) = tempfile::tempdir_in("/dev/shm") {
            let temp = shm.path().join("temp.duckdb");
            fs::write(&temp, b"new").unwrap();
            let dir = tempfile::tempdir().unwrap();
            check_copy_fallback(&temp, dir.path());
        }
    }

    fn check_copy_fallback(temp: &Path, dir: &Path) {
        let target = dir.join("target.duckdb");
        assert_eq!(publish(temp, &target), Ok(()));
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(
            copy_without_replacing(temp, &target),
            Err(CreateDatabaseError::AlreadyExists(target.clone()))
        );
        assert_eq!(fs::read(&target).unwrap(), b"new");
        let fresh = dir.join("fresh.duckdb");
        assert_eq!(copy_without_replacing(temp, &fresh), Ok(()));
        assert_eq!(fs::read(&fresh).unwrap(), b"new");
        check_copy_errors(temp, dir);
    }

    fn check_copy_errors(temp: &Path, dir: &Path) {
        let missing = dir.join("missing").join("copy.duckdb");
        assert!(copy_without_replacing(temp, &missing).is_err());
        let bad_source = dir.join("bad-source.duckdb");
        assert!(copy_without_replacing(&dir.join("missing-source"), &bad_source).is_err());
        #[cfg(unix)]
        {
            let partial = dir.join("partial.duckdb");
            assert!(copy_without_replacing(Path::new("/tmp"), &partial).is_err());
            assert!(!partial.exists());
        }
    }

    #[test]
    fn syncing_a_non_regular_publish_source_reports_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.duckdb");
        let result = publish(Path::new("/proc/version"), &target);
        assert!(result.is_err());
        assert!(!target.exists());
    }

    #[test]
    fn copy_open_failure_is_mapped() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("temp.duckdb");
        fs::write(&temp, b"new").unwrap();
        let target = dir.path().join("target.duckdb");
        let mut source = File::open(&temp).unwrap();
        let mut destination = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .unwrap();
        assert!(io::copy(&mut source, &mut destination).is_ok());
    }

    #[test]
    fn temporary_file_creation_gives_up_after_all_attempts() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.duckdb");
        assert!(matches!(
            TempFile::with_attempts(dir.path(), &target, 0),
            Err(CreateDatabaseError::Failed)
        ));
    }

    #[test]
    fn temporary_file_creation_reports_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.duckdb");
        let result = TempFile::new(&dir.path().join("missing"), &target);
        assert!(matches!(result, Err(CreateDatabaseError::MissingFolder(_))));
    }
}
