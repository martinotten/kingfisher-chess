use std::fs;
use std::io;
use std::time::{Duration, UNIX_EPOCH};

use kingfisher_app::open_game::{FileStamp, GameFileReader, OpenGameError, open_file};
use tempfile::tempdir;

use super::*;

#[test]
fn reads_a_file_into_bytes_and_a_stamp_matching_the_app_type() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("game.pgn");
    fs::write(&path, b"1. e4 *\n").unwrap();
    let reader = FileGameReader;
    let file = reader.read_file(&path).unwrap();
    assert_eq!(file.path, fs::canonicalize(&path).unwrap());
    assert_eq!(file.bytes, b"1. e4 *\n");
    assert_eq!(file.stamp.len(), file.bytes.len() as u64);
    assert!(file.stamp.modified_nanos().is_some());
    let opened = open_file(&reader, &path).unwrap();
    assert_eq!(opened.len(), 1);
    assert!(reader.is_file(&path));
    assert!(!reader.is_file(&dir.path().join("missing.pgn")));
    assert!(!reader.is_file(dir.path()));
}

#[test]
fn follows_a_symlink_to_the_canonical_target() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("real.pgn");
    fs::write(&target, b"1. d4 *").unwrap();
    #[cfg(unix)]
    {
        let link = dir.path().join("link.pgn");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let file = FileGameReader.read_file(&link).unwrap();
        assert_eq!(file.path, fs::canonicalize(&target).unwrap());
        assert_eq!(file.bytes, b"1. d4 *");
    }
}

#[test]
fn missing_and_directory_paths_have_distinct_errors() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.pgn");
    assert!(matches!(
        FileGameReader.read_file(&missing),
        Err(OpenGameError::NotFound(_))
    ));
    assert!(matches!(
        FileGameReader.read_file(dir.path()),
        Err(OpenGameError::IsDirectory(_))
    ));
}

#[test]
fn files_over_the_two_gigabyte_limit_are_refused_before_reading() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("huge.pgn");
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    let error = FileGameReader.read_file(&path).unwrap_err();
    assert!(matches!(
        error,
        OpenGameError::TooLarge { size, .. } if size == MAX_FILE_BYTES + 1
    ));
}

#[cfg(unix)]
#[test]
fn sockets_are_not_regular_files() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("socket");
    let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    assert!(matches!(
        FileGameReader.read_file(&path),
        Err(OpenGameError::NotAFile(_))
    ));
    assert!(!FileGameReader.is_file(&path));
}

#[test]
fn io_errors_are_classified_by_kind() {
    let path = Path::new("/some/file.pgn");
    assert!(matches!(
        map_error(path, io::Error::from(io::ErrorKind::NotFound)),
        OpenGameError::NotFound(_)
    ));
    assert!(matches!(
        map_error(path, io::Error::from(io::ErrorKind::PermissionDenied)),
        OpenGameError::PermissionDenied(_)
    ));
    let other = map_error(path, io::Error::from(io::ErrorKind::BrokenPipe));
    assert!(matches!(other, OpenGameError::Io { .. }));
    assert_eq!(system_time_nanos(UNIX_EPOCH), Some(0));
    assert_eq!(
        system_time_nanos(UNIX_EPOCH + Duration::from_nanos(9)),
        Some(9)
    );
    assert_eq!(system_time_nanos(UNIX_EPOCH - Duration::from_secs(1)), None);
    let _ = FileStamp::new(0, None, [0; 32]);
}
