use std::fs;

use kingfisher_app::save_game::{PlanExpectation, SaveFilePort, SaveGameError, SavePlan};
use tempfile::tempdir;

use super::*;

#[test]
fn reads_existing_and_missing_files_and_reports_directories() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("game.pgn");
    fs::write(&path, b"1. e4 *").unwrap();
    let port = FileSavePort;
    let read = port.read_file(&path).unwrap().unwrap();
    assert_eq!(read.bytes, b"1. e4 *");
    assert_eq!(read.stamp.len(), 7);
    assert!(
        port.read_file(&dir.path().join("missing.pgn"))
            .unwrap()
            .is_none()
    );
    let error = port.read_file(dir.path()).unwrap_err();
    assert!(matches!(error, SaveGameError::Io { .. }));
    let bad = path.join("child.pgn");
    let error = port.read_file(&bad).unwrap_err();
    assert!(matches!(error, SaveGameError::Io { .. }));
}

#[test]
fn creates_new_files_and_replaces_expected_stamps() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("new.pgn");
    let port = FileSavePort;
    let plan = SavePlan {
        path: path.clone(),
        bytes: b"1. e4 *".to_vec(),
        expectation: PlanExpectation::CreateNew,
    };
    let written = port.write_file(&plan).unwrap();
    assert_eq!(written.path, fs::canonicalize(&path).unwrap());
    assert_eq!(fs::read(&path).unwrap(), b"1. e4 *");
    let already = port.write_file(&plan).unwrap_err();
    assert!(matches!(already, SaveGameError::AlreadyExists(_)));

    let replacement = SavePlan {
        path: path.clone(),
        bytes: b"1. d4 *".to_vec(),
        expectation: PlanExpectation::Replace {
            expected: written.stamp,
        },
    };
    let new_stamp = port.write_file(&replacement).unwrap().stamp;
    assert_eq!(fs::read(&path).unwrap(), b"1. d4 *");
    let changed = port.write_file(&replacement).unwrap_err();
    assert!(matches!(changed, SaveGameError::ChangedElsewhere(_)));
    assert_eq!(fs::read(&path).unwrap(), b"1. d4 *");
    assert_ne!(new_stamp, written.stamp);
}

#[test]
fn read_only_and_missing_parent_failures_are_typed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("locked.pgn");
    fs::write(&path, b"old").unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();
    let port = FileSavePort;
    let stamp = port.read_file(&path).unwrap().unwrap().stamp;
    let plan = SavePlan {
        path: path.clone(),
        bytes: b"new".to_vec(),
        expectation: PlanExpectation::Replace { expected: stamp },
    };
    let error = port.write_file(&plan).unwrap_err();
    assert!(matches!(error, SaveGameError::ReadOnly(_)));
    fs::set_permissions(&path, permissions).unwrap();

    let missing_parent = dir.path().join("missing").join("game.pgn");
    let plan = SavePlan {
        path: missing_parent,
        bytes: b"new".to_vec(),
        expectation: PlanExpectation::CreateNew,
    };
    let error = port.write_file(&plan).unwrap_err();
    assert!(matches!(error, SaveGameError::Io { .. }));
}

#[cfg(unix)]
#[test]
fn writing_through_a_symlink_returns_the_clean_canonical_target() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("real.pgn");
    let link = dir.path().join("link.pgn");
    fs::write(&target, b"old").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let stamp = FileSavePort.read_file(&link).unwrap().unwrap().stamp;
    let plan = SavePlan {
        path: link.clone(),
        bytes: b"new".to_vec(),
        expectation: PlanExpectation::Replace { expected: stamp },
    };
    let written = FileSavePort.write_file(&plan).unwrap();
    assert_eq!(written.path, fs::canonicalize(&target).unwrap());
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&target).unwrap(), b"new");
}

#[test]
fn save_service_round_trips_through_real_atomic_writes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("game.pgn");
    fs::write(&path, b"[Event \"A\"]\n\n1. e4 *\n").unwrap();
    let port = FileSavePort;
    let read = port.read_file(&path).unwrap().unwrap();
    let stamp = read.stamp;
    let place = kingfisher_app::locate_game::FilePlace {
        path: fs::canonicalize(&path).unwrap(),
        index: 0,
        key: kingfisher_app::locate_game::GameKey::of_text("[Event \"A\"]\n\n1. e4 *"),
        stamp,
    };
    let service = kingfisher_app::save_game::SaveService::new();
    let outcome = service
        .save(
            &port,
            kingfisher_app::save_game::SaveRequest::in_place(
                place,
                "[Event \"A\"]\n\n1. e4 e5 *".into(),
                kingfisher_domain::edit_tree::Revision::from(1),
            ),
        )
        .unwrap();
    assert!(matches!(
        outcome,
        kingfisher_app::save_game::SaveOutcome::Saved(_)
    ));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[Event \"A\"]\n\n1. e4 e5 *\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn unreadable_regular_file_in_save_port_reports_io() {
    let error = FileSavePort
        .read_file(Path::new("/proc/self/mem"))
        .unwrap_err();
    assert!(matches!(error, SaveGameError::Io { .. }));
}
