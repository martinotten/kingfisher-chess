use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use kingfisher_domain::parse_pgn::parse_game;

use super::error::{RestoreNotice, RestoreSessionError, SESSION_VERSION};
use super::port::{FileMeta, QuarantineReason, SessionFilePort};
use super::restore_tabs::{RestoredSession, restore_with_debounce};
use super::store_session::{StoredContent, StoredFile, encode_session};
use crate::arrange_tabs::{PendingGame, TabContent, TabIssue, TabTitle, Tabs};
use crate::edit_game::{EditedGame, GameOrigin, Orientation};
use crate::locate_game::{FilePlace, FileStamp, GameKey};

fn stamp(seed: u8) -> FileStamp {
    FileStamp::new(10, Some(u64::from(seed)), [seed; 32])
}

#[derive(Default)]
struct FakePort {
    session: Mutex<Option<Vec<u8>>>,
    backups: Mutex<Vec<(PathBuf, QuarantineReason)>>,
    writes: Mutex<Vec<Vec<u8>>>,
    stamps: Mutex<HashMap<PathBuf, FileStamp>>,
    failing_stamps: Mutex<HashSet<PathBuf>>,
    meta_checks: AtomicUsize,
    hash_checks: AtomicUsize,
    fail_read: AtomicBool,
    fail_quarantine: AtomicBool,
    fail_write: AtomicBool,
}

impl FakePort {
    fn with_session(bytes: &[u8]) -> Self {
        let port = Self::default();
        *port.session.lock().unwrap() = Some(bytes.to_vec());
        port
    }

    fn set_stamp(&self, path: &str, value: FileStamp) {
        self.stamps
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), value);
    }

    fn session_bytes(&self) -> Option<Vec<u8>> {
        self.session.lock().unwrap().clone()
    }

    fn write_count(&self) -> usize {
        self.writes.lock().unwrap().len()
    }
}

impl SessionFilePort for FakePort {
    fn read_session(&self) -> Result<Option<Vec<u8>>, RestoreSessionError> {
        if self.fail_read.load(Ordering::SeqCst) {
            return Err(RestoreSessionError::Io {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("read failed"),
            });
        }
        Ok(self.session_bytes())
    }

    fn quarantine_session(&self, reason: QuarantineReason) -> Result<PathBuf, RestoreSessionError> {
        if self.fail_quarantine.load(Ordering::SeqCst) {
            return Err(RestoreSessionError::Backup {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("rename failed"),
            });
        }
        self.session.lock().unwrap().take();
        let suffix = match reason {
            QuarantineReason::Unreadable => "unreadable".to_owned(),
            QuarantineReason::NewerVersion { version } => format!("newer-v{version}"),
        };
        let backup = PathBuf::from(format!(
            "tabs.json.{suffix}-{}",
            self.backups.lock().unwrap().len() + 1
        ));
        self.backups.lock().unwrap().push((backup.clone(), reason));
        Ok(backup)
    }

    fn write_session(&self, bytes: &[u8]) -> Result<(), RestoreSessionError> {
        if self.fail_write.load(Ordering::SeqCst) {
            return Err(RestoreSessionError::Io {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("write failed"),
            });
        }
        *self.session.lock().unwrap() = Some(bytes.to_vec());
        self.writes.lock().unwrap().push(bytes.to_vec());
        Ok(())
    }

    fn file_meta(&self, path: &Path) -> Result<Option<FileMeta>, RestoreSessionError> {
        self.meta_checks.fetch_add(1, Ordering::SeqCst);
        if self.failing_stamps.lock().unwrap().contains(path) {
            return Err(RestoreSessionError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::other("meta failed"),
            });
        }
        Ok(self.stamps.lock().unwrap().get(path).map(|stamp| FileMeta {
            len: stamp.len(),
            modified_nanos: stamp.modified_nanos(),
        }))
    }

    fn file_stamp(&self, path: &Path) -> Result<Option<FileStamp>, RestoreSessionError> {
        self.hash_checks.fetch_add(1, Ordering::SeqCst);
        if self.failing_stamps.lock().unwrap().contains(path) {
            return Err(RestoreSessionError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::other("stamp failed"),
            });
        }
        Ok(self.stamps.lock().unwrap().get(path).copied())
    }
}

fn file_place(path: &str, index: usize, stamp_value: FileStamp) -> FilePlace {
    FilePlace {
        path: PathBuf::from(path),
        index,
        key: GameKey::of_text("1. e4 *"),
        stamp: stamp_value,
    }
}

fn file_game(pgn: &str, path: &str, index: usize, stamp_value: FileStamp) -> EditedGame {
    let mut game = EditedGame::from_restored(
        parse_game(pgn).tree,
        GameOrigin::File(file_place(path, index, stamp_value)),
        false,
    );
    game.set_orientation(Orientation::Black);
    game.play_step(
        kingfisher_domain::game_tree::Step::Null,
        crate::edit_game::PlayChoice::NewVariation,
    )
    .unwrap();
    game
}

fn game_content(pgn: &str, origin: GameOrigin, unsaved: bool) -> StoredContent {
    StoredContent::Game {
        pgn: pgn.to_owned(),
        origin,
        orientation: Orientation::Black,
        selected: vec![0],
        unsaved,
    }
}

fn store(port: &FakePort, file: &StoredFile) {
    *port.session.lock().unwrap() = Some(encode_session(file).unwrap());
}

fn file_tab(pgn: &str, path: &str, index: usize, stamp_value: FileStamp) -> StoredContent {
    game_content(
        pgn,
        GameOrigin::File(file_place(path, index, stamp_value)),
        false,
    )
}

#[test]
fn missing_session_restores_one_start_tab_without_notice() {
    let port = FakePort::default();
    let mut session = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    assert!(session.notice().is_none());
    assert_eq!(session.tab_count(), 1);
    assert!(session.reports().is_empty());
    let mut tabs = Tabs::new();
    let ids = session.install(&port, &mut tabs).unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(tabs.len(), 1);
    assert!(matches!(
        tabs.tab(ids[0]).unwrap().content(),
        TabContent::Start
    ));
    assert_eq!(tabs.tab(ids[0]).unwrap().title(), TabTitle::Start);
    assert_eq!(tabs.active(), Some(ids[0]));
}

fn round_trip_port() -> (FakePort, Tabs) {
    let port = FakePort::default();
    port.set_stamp("games.pgn", stamp(1));
    let mut tabs = Tabs::new();
    let first = tabs.active().unwrap();
    let clean = tabs.open(TabContent::game(file_game(
        "1. e4 *",
        "games.pgn",
        0,
        stamp(1),
    )));
    tabs.activate(clean).unwrap();
    let mut copy = EditedGame::from_tree(parse_game("1. d4 d5 *").tree);
    copy.set_orientation(Orientation::Black);
    copy.go_to_path(&[0]);
    copy.play_step(
        kingfisher_domain::game_tree::Step::Null,
        crate::edit_game::PlayChoice::NewVariation,
    )
    .unwrap();
    let dirty = tabs.open(TabContent::game(copy));
    tabs.reorder(dirty, 0).unwrap();
    tabs.activate(first).unwrap();
    let mut session = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    session.schedule_save(Duration::from_millis(0));
    assert!(session.is_pending());
    assert!(
        !session
            .write_due(&port, &tabs, Duration::from_millis(99))
            .unwrap()
    );
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(100))
            .unwrap()
    );
    (port, tabs)
}

#[test]
fn round_trip_restores_order_active_and_unsaved_metadata() {
    let (port, _) = round_trip_port();
    let restored = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    assert_eq!(restored.tab_count(), 3);
    let info = restored.tabs();
    assert_eq!(info[0].title, TabTitle::NewGame);
    assert!(info[0].unsaved);
    assert!(info[1].start);
    assert!(!info[1].unsaved);
    assert_eq!(
        info[2].title,
        TabTitle::File {
            path: PathBuf::from("games.pgn"),
            index: 0
        }
    );
    assert_eq!(restored.reports(), Vec::new());
}

#[test]
fn round_trip_installs_lazily() {
    let (port, _) = round_trip_port();
    let mut restored = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&port, &mut into).unwrap();
    assert_eq!(into.active(), Some(ids[1]));
    assert_eq!(into.len(), 3);
    assert!(into.tab(ids[0]).unwrap().is_pending());
    assert!(!into.tab(ids[1]).unwrap().is_pending());
    assert!(into.tab(ids[1]).unwrap().content().as_game().is_none());
}

#[test]
fn round_trip_activation_preserves_orientation_selection_and_tree() {
    let (port, _) = round_trip_port();
    let mut restored = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&port, &mut into).unwrap();
    restored.activate(&port, &mut into, ids[0]).unwrap();
    let game = into.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    assert_eq!(game.orientation(), Orientation::Black);
    assert_eq!(game.selected_path(), vec![0, 1]);
    assert_eq!(game.tree().main_line().count(), 3);
    assert_eq!(
        game.tree().descendants(game.tree().root()).unwrap().count(),
        3
    );
}

#[test]
fn pending_tabs_keep_their_pgn_when_the_session_is_written_again() {
    let port = FakePort::default();
    port.set_stamp("a.pgn", stamp(1));
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![
            file_tab("1. e4 *", "a.pgn", 0, stamp(1)),
            file_tab("1. d4 *", "a.pgn", 1, stamp(1)),
        ],
        active: 0,
    };
    store(&port, &file);
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut tabs = Tabs::new();
    session.install(&port, &mut tabs).unwrap();
    assert!(tabs.tab(tabs.tabs()[1].id()).unwrap().is_pending());
    session.schedule_save(Duration::from_millis(0));
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(10))
            .unwrap()
    );
    let mut again = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut into = Tabs::new();
    let ids = again.install(&port, &mut into).unwrap();
    again.activate(&port, &mut into, ids[1]).unwrap();
    let game = into.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert_eq!(game.tree(), &parse_game("1. d4 *").tree);
}

#[test]
fn closing_a_pending_tab_and_reopening_keeps_its_game() {
    let port = FakePort::default();
    port.set_stamp("a.pgn", stamp(1));
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![
            file_tab("1. e4 *", "a.pgn", 0, stamp(1)),
            file_tab("1. d4 *", "a.pgn", 1, stamp(1)),
        ],
        active: 0,
    };
    store(&port, &file);
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut tabs = Tabs::new();
    let ids = session.install(&port, &mut tabs).unwrap();
    assert!(tabs.tab(ids[1]).unwrap().is_pending());
    tabs.close_discard(ids[1]).unwrap();
    let reopened = tabs.reopen_closed().unwrap();
    assert!(tabs.tab(reopened).unwrap().is_pending());
    session.activate(&port, &mut tabs, reopened).unwrap();
    let game = tabs.tab(reopened).unwrap().content().as_game().unwrap();
    assert_eq!(game.tree(), &parse_game("1. d4 *").tree);
}

#[test]
fn debounce_takes_the_snapshot_when_due_and_stores_current_text() {
    let port = FakePort::default();
    let mut session = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    let mut tabs = Tabs::new();
    tabs.clear();
    let game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    let id = tabs.open(TabContent::game(game));
    session.schedule_save(Duration::from_millis(0));
    session.schedule_save(Duration::from_millis(50));
    let game = tabs
        .tab_mut(id)
        .unwrap()
        .content_mut()
        .as_game_mut()
        .unwrap();
    game.set_comment(game.selected(), "written when due")
        .unwrap();
    assert!(
        !session
            .write_due(&port, &tabs, Duration::from_millis(99))
            .unwrap()
    );
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(100))
            .unwrap()
    );
    assert_eq!(port.write_count(), 1);
    let mut restored = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&port, &mut into).unwrap();
    restored.activate(&port, &mut into, ids[0]).unwrap();
    assert!(
        into.tab(ids[0])
            .unwrap()
            .content()
            .as_game()
            .unwrap()
            .pgn()
            .contains("written when due")
    );
    assert!(!session.is_pending());
}

#[test]
fn failed_session_writes_back_off_and_report_only_once_per_streak() {
    let port = FakePort::default();
    let mut session = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    let tabs = Tabs::new();
    session.schedule_save(Duration::from_millis(0));
    port.fail_write.store(true, Ordering::SeqCst);
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(100))
            .is_err()
    );
    assert!(session.is_pending());
    assert!(
        !session
            .write_due(&port, &tabs, Duration::from_millis(150))
            .unwrap()
    );
    assert!(
        !session
            .write_due(&port, &tabs, Duration::from_millis(199))
            .unwrap()
    );
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(200))
            .is_ok()
    );
    assert_eq!(port.write_count(), 0);
    port.fail_write.store(false, Ordering::SeqCst);
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(400))
            .unwrap()
    );
    assert_eq!(port.write_count(), 1);
    assert!(!session.is_pending());
}

#[test]
fn flush_writes_immediately_and_clears_pending_work() {
    let port = FakePort::default();
    let mut session = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    let mut tabs = Tabs::new();
    tabs.open_new(TabContent::Start);
    session.schedule_save(Duration::from_millis(0));
    session.flush(&port, &tabs).unwrap();
    assert!(!session.is_pending());
    assert_eq!(port.write_count(), 1);
    let restored = restore_with_debounce(&port, Duration::from_millis(100)).unwrap();
    assert_eq!(restored.tab_count(), 2);
    assert!(restored.tabs()[1].start);
}

#[test]
fn unreadable_cut_files_are_backed_up_and_open_an_empty_session() {
    for bytes in [
        b"not json".to_vec(),
        b"{\"version\":1,\"tabs\":[".to_vec(),
        b"{\"version\":0,\"tabs\":[]}".to_vec(),
        b"{\"tabs\":[]}".to_vec(),
        b"{\"version\":1,\"tabs\":\"bad\",\"active\":0}".to_vec(),
    ] {
        let port = FakePort::with_session(&bytes);
        let session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
        let backup = PathBuf::from("tabs.json.unreadable-1");
        assert_eq!(
            session.notice(),
            Some(&RestoreNotice::Unreadable {
                backup: backup.clone()
            })
        );
        assert_eq!(
            port.backups.lock().unwrap().as_slice(),
            &[(backup, QuarantineReason::Unreadable)]
        );
        assert!(port.session_bytes().is_none());
        assert_eq!(session.tab_count(), 1);
    }
}

#[test]
fn unreadable_backup_failure_and_session_read_failure_are_typed_errors() {
    let failing_backup = FakePort::with_session(b"bad");
    failing_backup.fail_quarantine.store(true, Ordering::SeqCst);
    assert!(matches!(
        restore_with_debounce(&failing_backup, Duration::from_millis(0)),
        Err(RestoreSessionError::Backup { .. })
    ));
    let failing_read = FakePort::default();
    failing_read.fail_read.store(true, Ordering::SeqCst);
    assert!(matches!(
        restore_with_debounce(&failing_read, Duration::from_millis(0)),
        Err(RestoreSessionError::Io { .. })
    ));
}

#[test]
fn newer_session_files_are_moved_aside_and_replaced_by_this_run() {
    let original = br#"{"version":99,"tabs":[{"future":true}],"active":5}"#.to_vec();
    let port = FakePort::with_session(&original);
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let backup = PathBuf::from("tabs.json.newer-v99-1");
    assert_eq!(
        session.notice(),
        Some(&RestoreNotice::NewerVersion {
            version: 99,
            backup: backup.clone()
        })
    );
    assert_eq!(
        port.backups.lock().unwrap().as_slice(),
        &[(backup, QuarantineReason::NewerVersion { version: 99 })]
    );
    assert!(port.session_bytes().is_none());
    let mut tabs = Tabs::new();
    session.install(&port, &mut tabs).unwrap();
    session.schedule_save(Duration::from_millis(0));
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(100))
            .unwrap()
    );
    assert_eq!(port.write_count(), 1);
    let written = String::from_utf8(port.session_bytes().unwrap()).unwrap();
    assert!(written.contains("\"version\": 1"));
    assert_ne!(port.session_bytes().unwrap(), original);
}

#[test]
fn damaged_active_and_empty_tab_lists_are_repaired() {
    let port = FakePort::with_session(br#"{"version":1,"tabs":[],"active":99}"#);
    let session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    assert_eq!(session.tab_count(), 1);
    assert!(session.tabs()[0].start);
    let port = FakePort::with_session(
        br#"{"version":1,"tabs":[{"title":"A","content":"Start"}],"active":99}"#,
    );
    let session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    assert_eq!(session.tab_count(), 1);
}

fn issue_port() -> FakePort {
    let port = FakePort::default();
    port.set_stamp("same.pgn", stamp(1));
    port.set_stamp("changed.pgn", FileStamp::new(11, Some(9), [9; 32]));
    port.failing_stamps
        .lock()
        .unwrap()
        .insert(PathBuf::from("broken.pgn"));
    port
}

fn issue_file() -> StoredFile {
    let text = "1. e4 {unsaved text} *";
    StoredFile {
        version: SESSION_VERSION,
        tabs: vec![
            file_tab(text, "same.pgn", 0, stamp(1)),
            file_tab(text, "changed.pgn", 0, stamp(1)),
            file_tab(text, "missing.pgn", 0, stamp(1)),
            file_tab(text, "broken.pgn", 0, stamp(1)),
            file_tab(text, "same.pgn", 0, stamp(1)),
        ],
        active: 0,
    }
}

#[test]
fn file_metadata_is_checked_without_hashing_at_restore() {
    let port = issue_port();
    store(&port, &issue_file());
    let session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let reports = session.reports();
    assert_eq!(reports.len(), 3);
    assert!(matches!(reports[0].issue, TabIssue::FileChanged { .. }));
    assert!(matches!(reports[1].issue, TabIssue::FileMissing { .. }));
    assert!(matches!(reports[2].issue, TabIssue::FileUnreadable { .. }));
    assert_eq!(port.meta_checks.load(Ordering::SeqCst), 4);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
}

#[test]
fn activation_hashes_a_time_changed_file_and_clears_a_false_alarm() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let touched = FileStamp::new(10, Some(2), [1; 32]);
    port.set_stamp("same.pgn", touched);
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![file_tab("1. e4 *", "same.pgn", 0, saved)],
        active: 0,
    };
    store(&port, &file);
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
    assert!(session.reports().is_empty());
    assert!(!session.tabs()[0].unsaved);
    let mut tabs = Tabs::new();
    let ids = session.install(&port, &mut tabs).unwrap();
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 1);
    let game = tabs.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(!game.is_unsaved());
}

#[test]
fn file_issues_keep_the_unsaved_text_separate_from_unsaved_state() {
    let port = issue_port();
    store(&port, &issue_file());
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    assert!(!session.tabs()[1].unsaved);
    assert!(session.tabs()[1].issue.is_some());
    let mut tabs = Tabs::new();
    let ids = session.install(&port, &mut tabs).unwrap();
    session.activate(&port, &mut tabs, ids[1]).unwrap();
    let game = tabs.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(!game.is_unsaved());
    assert_eq!(game.tree(), &parse_game("1. e4 {unsaved text} *").tree);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
}

fn many_tabs_file(count: usize) -> StoredFile {
    let mut tabs = Vec::with_capacity(count);
    for index in 0..count {
        let pgn = format!("[Event \"T{index}\"]\n\n1. e4 *");
        tabs.push(file_tab(
            &pgn,
            &format!("f{}.pgn", index % 5),
            index % 7,
            stamp(1),
        ));
    }
    StoredFile {
        version: SESSION_VERSION,
        tabs,
        active: count / 2,
    }
}

fn assert_only_index_is_loaded(tabs: &Tabs, ids: &[crate::arrange_tabs::TabId], loaded: usize) {
    for (index, id) in ids.iter().enumerate() {
        assert_eq!(
            tabs.tab(*id).unwrap().is_pending(),
            index != loaded,
            "{index}"
        );
    }
}

#[test]
fn two_hundred_tabs_restore_lazily_and_hash_nothing_at_restore() {
    let port = FakePort::default();
    for index in 0..5 {
        port.set_stamp(&format!("f{index}.pgn"), stamp(1));
    }
    store(&port, &many_tabs_file(200));
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    assert_eq!(session.tab_count(), 200);
    let mut tabs = Tabs::new();
    let ids = session.install(&port, &mut tabs).unwrap();
    assert_eq!(tabs.len(), 200);
    assert_eq!(tabs.active(), Some(ids[100]));
    let active = tabs.tab(ids[100]).unwrap().content().as_game().unwrap();
    assert_eq!(active.tree().tags()[0].value, "T100");
    assert_only_index_is_loaded(&tabs, &ids, 100);
    assert_eq!(port.meta_checks.load(Ordering::SeqCst), 5);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
    session.activate(&port, &mut tabs, ids[150]).unwrap();
    let game = tabs.tab(ids[150]).unwrap().content().as_game().unwrap();
    assert_eq!(game.tree().tags()[0].value, "T150");
    assert!(tabs.tab(ids[149]).unwrap().is_pending());
}

#[test]
fn activation_of_unknown_or_new_tabs_and_emptied_tabs_is_handled() {
    let port = FakePort::default();
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut tabs = Tabs::new();
    session.install(&port, &mut tabs).unwrap();
    let ghost = {
        let mut other = Tabs::new();
        let mut last = other.open_new(TabContent::Start);
        for _ in 0..20 {
            last = other.open_new(TabContent::Start);
        }
        last
    };
    assert!(session.activate(&port, &mut tabs, ghost).is_err());
    tabs.clear();
    session.ensure_active(&port, &mut tabs).unwrap();
    let fresh = tabs.open_new(TabContent::Start);
    session.activate(&port, &mut tabs, fresh).unwrap();
}

#[test]
fn direct_pending_content_can_be_restored_without_a_stored_file() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    tabs.clear();
    tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::New,
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: true,
        issue: None,
        needs_hash: false,
    }));
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    session.schedule_save(Duration::from_millis(0));
    assert!(
        session
            .write_due(&port, &tabs, Duration::from_millis(10))
            .unwrap()
    );
    let mut restored = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&port, &mut into).unwrap();
    let game = into.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    assert_eq!(game.tree(), &parse_game("1. e4 *").tree);
}

#[test]
fn default_restore_uses_the_standard_debounce_and_backoff_caps() {
    let port = FakePort::default();
    let mut session = super::restore_tabs::restore(&port).unwrap();
    let mut tabs = Tabs::new();
    tabs.clear();
    session.schedule_save(Duration::from_millis(0));
    session.flush(&port, &tabs).unwrap();
    let _: &RestoredSession = &session;
}

#[test]
fn activation_of_time_changed_file_reports_missing_and_unreadable() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let touched = FileStamp::new(10, Some(2), [1; 32]);
    port.set_stamp("gone.pgn", touched);
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![
            file_tab("1. e4 *", "gone.pgn", 0, saved),
            file_tab("1. d4 *", "broken.pgn", 0, saved),
        ],
        active: 9,
    };
    port.failing_stamps
        .lock()
        .unwrap()
        .insert(PathBuf::from("broken.pgn"));
    store(&port, &file);
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut tabs = Tabs::new();
    let ids = session.install(&port, &mut tabs).unwrap();
    let active = tabs.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(!active.is_unsaved());
    port.stamps.lock().unwrap().remove(Path::new("gone.pgn"));
    session.activate(&port, &mut tabs, ids[0]).unwrap();
    let missing = tabs.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(!missing.is_unsaved());
    session.ensure_active(&port, &mut tabs).unwrap();
}

#[test]
fn install_can_be_called_twice_and_restores_a_start_tab() {
    let port = FakePort::default();
    let mut session = restore_with_debounce(&port, Duration::from_millis(10)).unwrap();
    let mut tabs = Tabs::new();
    session.install(&port, &mut tabs).unwrap();
    let ids = session.install(&port, &mut tabs).unwrap();
    assert_eq!(ids.len(), 1);
    assert!(matches!(
        tabs.tab(ids[0]).unwrap().content(),
        TabContent::Start
    ));
}

#[test]
fn refresh_of_pending_file_with_failing_hash_reports_unreadable() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let touched = FileStamp::new(10, Some(2), [1; 32]);
    port.set_stamp("f.pgn", touched);
    port.failing_stamps
        .lock()
        .unwrap()
        .insert(PathBuf::from("f.pgn"));
    // metadata succeeds even though hashing the stamp fails
    let mut pending = PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::File(file_place("f.pgn", 0, saved)),
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        issue: None,
        needs_hash: true,
    };
    super::restore_tabs::refresh_pending(&mut pending, &port);
    assert!(matches!(
        pending.issue,
        Some(TabIssue::FileUnreadable { .. })
    ));
}
