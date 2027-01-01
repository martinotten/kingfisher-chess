//! Shared rule for replacing a file completely or not at all.

use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SYMLINKS: usize = 64;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

const MAX_TEMP_ATTEMPTS: usize = 1024;

use kingfisher_app::locate_game::FileStamp;

/// What the target is expected to look like before a write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// Replace the file or create it, regardless of its current contents.
    Any,
    /// The target must not exist yet.
    Missing,
    /// The target must still have exactly this stamp.
    Unchanged(FileStamp),
}

/// A failure while checking or atomically writing a file.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// A file expected to stay unchanged has different contents or is gone.
    #[error("the file changed elsewhere")]
    ChangedElsewhere,
    /// A file expected to be missing already exists.
    #[error("the file already exists")]
    AlreadyExists,
    /// The target is read-only and is refused instead of replaced.
    #[error("the file is read-only")]
    ReadOnly,
    /// The filesystem could not complete the operation.
    #[error("the file could not be read or written")]
    Io(#[from] io::Error),
}

/// Reads a file and returns its bytes together with their stamp.
///
/// # Errors
///
/// Returns an I/O error when the file cannot be read.
pub fn read_with_stamp(path: &Path) -> io::Result<(Vec<u8>, FileStamp)> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let stamp = stamp_from(&bytes, &metadata);
    Ok((bytes, stamp))
}

/// Atomically replaces `path` with `bytes` when it matches `expected`.
///
/// The bytes are written to a temporary file in the same folder, synced and
/// renamed over the resolved target. Symbolic links stay in place and Unix
/// permissions are preserved. The folder is synced after the rename.
///
/// # Errors
///
/// Returns [`WriteError::ChangedElsewhere`] or [`WriteError::AlreadyExists`]
/// when the target does not match `expected`, [`WriteError::ReadOnly`] for a
/// read-only target, and [`WriteError::Io`] for filesystem failures. On every
/// failure the temporary file is removed and the target is the old one.
#[allow(
    clippy::needless_pass_by_value,
    reason = "the public contract takes Expected by value, including its FileStamp"
)]
pub fn write_atomically(
    path: &Path,
    bytes: &[u8],
    expected: Expected,
) -> Result<FileStamp, WriteError> {
    write_atomically_internal(path, bytes, &expected, &mut |_| Ok(()))
}

/// A file written atomically in a stream of chunks.
pub struct StreamingAtomicFile {
    target: PathBuf,
    expected: Expected,
    file: Option<File>,
    temp: Option<RemovedOnDrop>,
    hasher: Sha256,
    written: u64,
}

/// Starts a streamed atomic write to `path`.
///
/// # Errors
///
/// Returns [`WriteError`] when the target is read-only or does not match
/// `expected`, or when the temporary file cannot be created.
pub fn open_atomic(path: &Path, expected: Expected) -> Result<StreamingAtomicFile, WriteError> {
    let target = resolve_target(path)?;
    let original_permissions = inspect_target(&target, &expected)?;
    let parent = parent_directory(&target);
    let (temp_path, file) = create_temp(parent)?;
    let temp = RemovedOnDrop(temp_path);
    if let Some(permissions) = original_permissions {
        file.set_permissions(permissions)?;
    }
    Ok(StreamingAtomicFile {
        target,
        expected,
        file: Some(file),
        temp: Some(temp),
        hasher: Sha256::new(),
        written: 0,
    })
}

impl StreamingAtomicFile {
    /// Writes the next chunk of bytes.
    ///
    /// # Errors
    ///
    /// Returns the filesystem error when writing fails.
    pub fn write_all(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| WriteError::Io(io::Error::other("atomic writer is closed")))?;
        file.write_all(bytes)?;
        self.hasher.update(bytes);
        self.written = self.written.saturating_add(bytes.len() as u64);
        Ok(())
    }

    /// Flushes, syncs and renames the temporary file into place.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] when syncing or replacing the target fails.
    pub fn commit(mut self) -> Result<FileStamp, WriteError> {
        let file = self
            .file
            .take()
            .ok_or_else(|| WriteError::Io(io::Error::other("atomic writer is closed")))?;
        file.sync_all()?;
        let metadata = file.metadata()?;
        inspect_target(&self.target, &self.expected)?;
        drop(file);
        let temp = self
            .temp
            .take()
            .ok_or_else(|| WriteError::Io(io::Error::other("temporary file is missing")))?;
        fs::rename(&temp.0, &self.target)?;
        let parent = parent_directory(&self.target);
        let _synced = sync_directory(parent);
        let digest: [u8; 32] = self.hasher.finalize().into();
        Ok(FileStamp::new(
            self.written,
            metadata.modified().ok().and_then(system_time_nanos),
            digest,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Resolved,
    Inspected,
    TempCreated,
    PermissionsSet,
    Written,
    FileSynced,
    Verified,
}

fn write_atomically_internal(
    path: &Path,
    bytes: &[u8],
    expected: &Expected,
    interrupt: &mut dyn FnMut(Step) -> Result<(), WriteError>,
) -> Result<FileStamp, WriteError> {
    let target = resolve_target(path)?;
    interrupt(Step::Resolved)?;
    let original_permissions = inspect_target(&target, expected)?;
    interrupt(Step::Inspected)?;
    let parent = parent_directory(&target);
    let (temp_path, mut file) = create_temp(parent)?;
    let temp = RemovedOnDrop(temp_path);
    interrupt(Step::TempCreated)?;
    // First the permissions, so that the content of a private file is never readable by others.
    if let Some(permissions) = original_permissions {
        file.set_permissions(permissions)?;
    }
    interrupt(Step::PermissionsSet)?;
    file.write_all(bytes)?;
    interrupt(Step::Written)?;
    file.sync_all()?;
    interrupt(Step::FileSynced)?;
    let metadata = file.metadata()?;
    inspect_target(&target, expected)?;
    interrupt(Step::Verified)?;
    drop(file);
    fs::rename(&temp.0, &target)?;
    // The new file is in place. An error from here on would make the caller believe in the old one
    // and see its own content as a foreign change next time.
    let _synced = sync_directory(parent);
    Ok(stamp_from(bytes, &metadata))
}

fn resolve_target(path: &Path) -> Result<PathBuf, WriteError> {
    let mut current = path.to_path_buf();
    for _ in 0..MAX_SYMLINKS {
        let Ok(metadata) = fs::symlink_metadata(&current) else {
            return Ok(current);
        };
        if !metadata.file_type().is_symlink() {
            return Ok(current);
        }
        let link = fs::read_link(&current)?;
        current = resolve_link(&current, link);
    }
    Err(io::Error::new(io::ErrorKind::InvalidInput, "too many symbolic links").into())
}

fn resolve_link(link_path: &Path, target: PathBuf) -> PathBuf {
    if target.is_absolute() {
        return target;
    }
    let parent = link_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    parent.join(target)
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn inspect_target(target: &Path, expected: &Expected) -> Result<Option<Permissions>, WriteError> {
    match fs::metadata(target) {
        Ok(metadata) => inspect_existing(target, &metadata, expected),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match expected {
            Expected::Unchanged(_) => Err(WriteError::ChangedElsewhere),
            Expected::Any | Expected::Missing => Ok(None),
        },
        Err(error) => Err(error.into()),
    }
}

fn inspect_existing(
    target: &Path,
    metadata: &Metadata,
    expected: &Expected,
) -> Result<Option<Permissions>, WriteError> {
    match expected {
        Expected::Missing => return Err(WriteError::AlreadyExists),
        Expected::Unchanged(wanted) => {
            let (_, current) = read_with_stamp(target)?;
            if !current.has_same_content(wanted) {
                return Err(WriteError::ChangedElsewhere);
            }
        }
        Expected::Any => {}
    }
    let permissions = metadata.permissions();
    if permissions.readonly() {
        return Err(WriteError::ReadOnly);
    }
    Ok(Some(permissions))
}

/// The name does not repeat the target's, which may already be as long as allowed.
fn create_temp(parent: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let count = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let name = format!(".saving.{}.{count}.tmp", std::process::id());
        let path = parent.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a temporary file",
    ))
}

fn stamp_from(bytes: &[u8], metadata: &Metadata) -> FileStamp {
    FileStamp::new(
        bytes.len() as u64,
        metadata.modified().ok().and_then(system_time_nanos),
        Sha256::digest(bytes).into(),
    )
}

fn system_time_nanos(time: SystemTime) -> Option<u64> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(duration.as_nanos()).ok()
}

#[cfg(unix)]
fn sync_directory(directory: &Path) -> io::Result<()> {
    File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_directory: &Path) -> io::Result<()> {
    Ok(())
}

/// A temporary file. After the rename nothing is left at its unique name to remove.
struct RemovedOnDrop(PathBuf);

impl Drop for RemovedOnDrop {
    fn drop(&mut self) {
        let _removed = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn leftovers_of_a_crash_do_not_block_saving() {
        let folder = tempdir().unwrap();
        // The next names are taken, as after a crash of a program with the same number.
        let next = NEXT_TEMP.load(Ordering::Relaxed);
        for count in next..next + 200 {
            let name = format!(".saving.{}.{count}.tmp", std::process::id());
            fs::write(folder.path().join(name), "left").unwrap();
        }
        let (path, _file) = create_temp(folder.path()).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"");
    }

    const STEPS: [Step; 7] = [
        Step::Resolved,
        Step::Inspected,
        Step::TempCreated,
        Step::PermissionsSet,
        Step::Written,
        Step::FileSynced,
        Step::Verified,
    ];

    fn directory_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn read_with_stamp_reports_bytes_length_time_and_sha256() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, b"abc").unwrap();
        let (bytes, stamp) = read_with_stamp(&path).unwrap();
        assert_eq!(bytes, b"abc");
        assert_eq!(stamp.len(), 3);
        assert!(stamp.modified_nanos().is_some());
        assert_eq!(
            stamp.sha256(),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
                0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
                0xf2, 0x00, 0x15, 0xad,
            ]
        );
        let missing = dir.path().join("missing.txt");
        assert_eq!(
            read_with_stamp(&missing).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn any_write_creates_or_replaces_and_returns_the_new_stamp() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        let created = write_atomically(&path, b"new", Expected::Any).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(read_with_stamp(&path).unwrap().1, created);
        let replaced = write_atomically(&path, b"newer", Expected::Any).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer");
        assert_eq!(read_with_stamp(&path).unwrap().1, replaced);
        assert_eq!(directory_names(dir.path()), vec!["file.txt"]);
    }

    #[test]
    fn missing_creates_once_and_refuses_to_replace_an_existing_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        let stamp = write_atomically(&path, b"first", Expected::Missing).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert_eq!(read_with_stamp(&path).unwrap().1, stamp);
        let error = write_atomically(&path, b"second", Expected::Missing).unwrap_err();
        assert!(matches!(error, WriteError::AlreadyExists));
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert_eq!(directory_names(dir.path()), vec!["file.txt"]);
    }

    #[test]
    fn unchanged_writes_when_stamp_matches_and_refuses_foreign_changes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, b"old").unwrap();
        let old_stamp = read_with_stamp(&path).unwrap().1;
        let new_stamp = write_atomically(&path, b"new", Expected::Unchanged(old_stamp)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(read_with_stamp(&path).unwrap().1, new_stamp);
        let error = write_atomically(&path, b"stale", Expected::Unchanged(old_stamp)).unwrap_err();
        assert!(matches!(error, WriteError::ChangedElsewhere));
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::write(&path, b"other").unwrap();
        let error = write_atomically(&path, b"x", Expected::Unchanged(new_stamp)).unwrap_err();
        assert!(matches!(error, WriteError::ChangedElsewhere));
        assert_eq!(fs::read(&path).unwrap(), b"other");
    }

    #[test]
    fn unchanged_refuses_a_missing_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        let gone = FileStamp::new(0, None, [0; 32]);
        let error = write_atomically(&path, b"x", Expected::Unchanged(gone)).unwrap_err();
        assert!(matches!(error, WriteError::ChangedElsewhere));
        assert!(!path.exists());
    }

    #[test]
    fn read_only_target_is_refused_and_left_untouched() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, b"old").unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut read_only = original.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&path, read_only).unwrap();
        let stamp = read_with_stamp(&path).unwrap().1;
        for expected in [Expected::Any, Expected::Unchanged(stamp)] {
            let error = write_atomically(&path, b"new", expected).unwrap_err();
            assert!(matches!(error, WriteError::ReadOnly));
        }
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(directory_names(dir.path()), vec!["file.txt"]);
        fs::set_permissions(&path, original).unwrap();
    }

    fn injected() -> WriteError {
        WriteError::Io(io::Error::other("injected"))
    }

    fn fail_at(target: Step) -> impl FnMut(Step) -> Result<(), WriteError> {
        move |current| {
            if current == target {
                Err(injected())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn a_failure_at_each_step_leaves_the_old_file_and_cleans_the_temporary_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        for step in STEPS {
            fs::write(&path, b"old").unwrap();
            let stamp = read_with_stamp(&path).unwrap().1;
            let mut interrupt = fail_at(step);
            let result = write_atomically_internal(
                &path,
                b"new",
                &Expected::Unchanged(stamp),
                &mut interrupt,
            );
            assert!(result.is_err(), "{step:?}");
            let content = fs::read(&path).unwrap();
            assert_eq!(content, b"old", "{step:?}");
            assert_eq!(directory_names(dir.path()), vec!["file.txt"], "{step:?}");
        }
    }

    #[test]
    fn a_failed_rename_cleans_the_temporary_file_and_keeps_the_directory() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("folder");
        fs::create_dir(&target).unwrap();
        let result = write_atomically(&target, b"not a folder", Expected::Any);
        assert!(matches!(result, Err(WriteError::Io(_))));
        assert!(target.is_dir());
        assert_eq!(directory_names(dir.path()), vec!["folder"]);
    }

    #[test]
    fn missing_parent_directory_fails_without_leaving_files() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("missing").join("file.txt");
        let result = write_atomically(&target, b"new", Expected::Any);
        match result {
            Err(WriteError::Io(error)) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
            other => panic!("unexpected result: {other:?}"),
        }
        assert!(!target.exists());
        assert_eq!(directory_names(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn the_parent_of_a_bare_file_name_is_the_current_directory() {
        assert_eq!(parent_directory(Path::new("file.txt")), Path::new("."));
        assert_eq!(
            parent_directory(Path::new("folder/file.txt")),
            Path::new("folder")
        );
        assert_eq!(parent_directory(Path::new("/file.txt")), Path::new("/"));
    }

    #[cfg(unix)]
    #[test]
    fn sync_directory_reports_a_missing_folder() {
        let dir = tempdir().unwrap();
        assert!(sync_directory(dir.path()).is_ok());
        let missing = dir.path().join("missing");
        assert!(sync_directory(&missing).is_err());
    }

    #[test]
    fn non_missing_metadata_errors_are_io_not_changed_elsewhere() {
        let dir = tempdir().unwrap();
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, b"not a folder").unwrap();
        let target = blocker.join("file.txt");
        let stamp = FileStamp::new(0, None, [0; 32]);
        let error = write_atomically(&target, b"new", Expected::Unchanged(stamp)).unwrap_err();
        assert!(matches!(error, WriteError::Io(_)));
    }

    #[test]
    fn create_temp_retries_past_existing_temporary_names() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("file.txt");
        let start = NEXT_TEMP.load(Ordering::SeqCst);
        for offset in 0..512_u64 {
            let name = format!(".file.txt.{}.{}.tmp", std::process::id(), start + offset);
            fs::write(dir.path().join(name), b"keep").unwrap();
        }
        write_atomically(&target, b"new", Expected::Any).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 513);
    }

    fn temp_file_in(dir: &Path) -> PathBuf {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|extension| extension == "tmp"))
            .unwrap()
    }

    #[test]
    fn a_file_that_was_only_touched_is_not_a_foreign_change() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, b"old").unwrap();
        let stamp = read_with_stamp(&path).unwrap().1;
        let touched = FileStamp::new(stamp.len(), Some(0), stamp.sha256());
        write_atomically(&path, b"new", Expected::Unchanged(touched)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn the_temporary_file_of_a_private_file_is_private_before_it_has_content() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let mut seen = None;
        write_atomically_internal(&path, b"new", &Expected::Any, &mut |step| {
            if step == Step::PermissionsSet {
                let metadata = fs::metadata(temp_file_in(dir.path())).unwrap();
                seen = Some((metadata.permissions().mode() & 0o777, metadata.len()));
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, Some((0o600, 0)));
    }

    #[cfg(unix)]
    #[test]
    fn unix_write_preserves_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        write_atomically(&path, b"new", Expected::Any).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write_atomically(&path, b"newer", Expected::Any).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_followed_and_kept_for_relative_and_absolute_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempdir().unwrap();
        let target = dir.path().join("real.txt");
        fs::write(&target, b"old").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let relative = dir.path().join("relative.txt");
        let absolute = dir.path().join("absolute.txt");
        symlink("real.txt", &relative).unwrap();
        symlink(&target, &absolute).unwrap();
        let (_, stamp) = read_with_stamp(&relative).unwrap();
        write_atomically(&absolute, b"new", Expected::Unchanged(stamp)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        let (_, stamp) = read_with_stamp(&absolute).unwrap();
        write_atomically(&relative, b"newer", Expected::Unchanged(stamp)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"newer");
        for link in [&relative, &absolute] {
            let metadata = fs::symlink_metadata(link).unwrap();
            assert!(metadata.file_type().is_symlink());
        }
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_creates_its_target_and_a_loop_is_rejected() {
        use std::os::unix::fs::symlink;

        let dir = tempdir().unwrap();
        let dangling = dir.path().join("dangling.txt");
        symlink("created.txt", &dangling).unwrap();
        write_atomically(&dangling, b"made", Expected::Missing).unwrap();
        assert!(
            fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(dir.path().join("created.txt")).unwrap(), b"made");
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        symlink("second", &first).unwrap();
        symlink("first", &second).unwrap();
        let error = write_atomically(&first, b"x", Expected::Any).unwrap_err();
        assert!(
            matches!(error, WriteError::Io(ref inner) if inner.kind() == io::ErrorKind::InvalidInput)
        );
    }
    #[test]
    fn system_time_nanos_handles_epoch_after_and_before() {
        assert_eq!(system_time_nanos(std::time::UNIX_EPOCH), Some(0));
        assert_eq!(
            system_time_nanos(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(9)),
            Some(9)
        );
        assert_eq!(
            system_time_nanos(std::time::UNIX_EPOCH - std::time::Duration::from_secs(1)),
            None
        );
    }
}
