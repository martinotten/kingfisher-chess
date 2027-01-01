use std::fs;

use kingfisher_app::locate_game::FileStamp;
use kingfisher_app::restore_session::{QuarantineReason, RestoreSessionError, SessionFilePort};
use tempfile::tempdir;

use super::*;

#[test]
fn missing_session_reads_as_none_and_written_session_round_trips_atomically() {
    let dir = tempdir().unwrap();
    let port = FileSessionPort::new(dir.path());
    assert_eq!(port.path(), dir.path().join(FILE_NAME));
    assert!(port.read_session().unwrap().is_none());
    port.write_session(b"{\"version\":1}\n").unwrap();
    assert_eq!(
        port.read_session().unwrap().as_deref(),
        Some(&b"{\"version\":1}\n"[..])
    );
    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec![FILE_NAME]);
}

#[test]
fn unreadable_session_is_moved_aside_without_overwriting_earlier_backups() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let earlier = dir.path().join("tabs.json.unreadable-1");
    fs::write(&earlier, b"earlier").unwrap();
    fs::write(&path, b"broken").unwrap();
    let port = FileSessionPort::new(dir.path());
    let backup = port
        .quarantine_session(QuarantineReason::Unreadable)
        .unwrap();
    assert_eq!(backup, dir.path().join("tabs.json.unreadable-2"));
    assert!(!path.exists());
    assert_eq!(fs::read(&earlier).unwrap(), b"earlier");
    assert_eq!(fs::read(&backup).unwrap(), b"broken");
}

#[test]
fn newer_session_backup_name_contains_its_version_and_skips_existing() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, b"future").unwrap();
    let port = FileSessionPort::new(dir.path());
    let backup = port
        .quarantine_session(QuarantineReason::NewerVersion { version: 7 })
        .unwrap();
    assert_eq!(backup, dir.path().join("tabs.json.newer-v7-1"));
    fs::write(&path, b"again").unwrap();
    let second = port
        .quarantine_session(QuarantineReason::NewerVersion { version: 7 })
        .unwrap();
    assert_eq!(second, dir.path().join("tabs.json.newer-v7-2"));
}

#[test]
fn missing_session_cannot_be_quarantined() {
    let dir = tempdir().unwrap();
    let port = FileSessionPort::new(dir.path());
    assert!(matches!(
        port.quarantine_session(QuarantineReason::Unreadable),
        Err(RestoreSessionError::Backup { .. })
    ));
}

#[test]
fn session_read_and_write_failures_are_typed_io_errors() {
    let dir = tempdir().unwrap();
    let port = FileSessionPort::new(dir.path());
    fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
    assert!(matches!(
        port.read_session(),
        Err(RestoreSessionError::Io { .. })
    ));
    let missing_profile = dir.path().join("missing");
    let port = FileSessionPort::new(&missing_profile);
    assert!(matches!(
        port.write_session(b"data"),
        Err(RestoreSessionError::Io { .. })
    ));
}

#[test]
fn read_only_session_target_is_reported_as_io() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, b"old").unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();
    let port = FileSessionPort::new(dir.path());
    assert!(matches!(
        port.write_session(b"new"),
        Err(RestoreSessionError::Io { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), b"old");
    fs::set_permissions(&path, permissions).unwrap();
}

#[test]
fn game_file_metadata_is_cheap_and_errors_are_typed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("game.pgn");
    fs::write(&path, b"1. e4 *").unwrap();
    let port = FileSessionPort::new(dir.path());
    assert!(
        port.file_meta(&dir.path().join("missing.pgn"))
            .unwrap()
            .is_none()
    );
    let meta = port.file_meta(&path).unwrap().unwrap();
    assert_eq!(meta.len, 7);
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let since_1970 = modified.duration_since(UNIX_EPOCH).unwrap();
    assert_eq!(
        meta.modified_nanos.map(u128::from),
        Some(since_1970.as_nanos())
    );
    assert!(matches!(
        port.file_meta(dir.path()),
        Err(RestoreSessionError::Io { .. })
    ));
    let nested = path.join("child");
    assert!(matches!(
        port.file_meta(&nested),
        Err(RestoreSessionError::Io { .. })
    ));
}

#[test]
fn game_file_stamps_report_present_missing_and_directory_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("game.pgn");
    fs::write(&path, b"1. e4 *").unwrap();
    let port = FileSessionPort::new(dir.path());
    assert!(
        port.file_stamp(&dir.path().join("missing.pgn"))
            .unwrap()
            .is_none()
    );
    let stamp = port.file_stamp(&path).unwrap().unwrap();
    assert_eq!(stamp.len(), 7);
    assert!(matches!(
        port.file_stamp(dir.path()),
        Err(RestoreSessionError::Io { .. })
    ));
    let nested = path.join("child");
    assert!(matches!(
        port.file_stamp(&nested),
        Err(RestoreSessionError::Io { .. })
    ));
    let _ = FileStamp::new(0, None, [0; 32]);
}

#[cfg(target_os = "linux")]
#[test]
fn unreadable_regular_file_stamp_reports_io() {
    let dir = tempdir().unwrap();
    let port = FileSessionPort::new(dir.path());
    let error = port.file_stamp(Path::new("/proc/self/mem")).unwrap_err();
    assert!(matches!(error, RestoreSessionError::Io { .. }));
}
