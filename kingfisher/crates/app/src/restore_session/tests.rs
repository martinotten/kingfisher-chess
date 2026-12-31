#![allow(
    clippy::cognitive_complexity,
    reason = "session tests assemble whole stored files and assert restoration end to end"
)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::ThreadId;
use std::time::Duration;

use kingfisher_domain::parse_pgn::parse_game;

use super::error::{RestoreNotice, RestoreSessionError, SESSION_VERSION};
use super::port::{FileMeta, QuarantineReason, SessionFilePort};
use super::resolve_tab::{apply_activation, apply_check, take_activation, take_check};
use super::restore_tabs::restore;
use super::store_session::{StoredContent, StoredFile, encode_session};
use super::write_session::{SESSION_DEBOUNCE_MS, WriteSession};
use super::write_tabs::ActivityGame;
use crate::arrange_tabs::{ActivityKind, PendingGame, TabContent, TabId, TabTitle, Tabs};
use crate::edit_game::{EditedGame, GameOrigin, Orientation};
use crate::locate_game::TabIssue;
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
    write_thread: Mutex<Option<ThreadId>>,
    hash_thread: Mutex<Option<ThreadId>>,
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
        *self.write_thread.lock().unwrap() = Some(std::thread::current().id());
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
        *self.hash_thread.lock().unwrap() = Some(std::thread::current().id());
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

fn write_due(
    writer: &mut WriteSession,
    port: &dyn SessionFilePort,
    tabs: &Tabs,
    now: Duration,
) -> Result<bool, RestoreSessionError> {
    let Some(request) = writer.take_write_request(tabs, now, &HashMap::new())? else {
        return Ok(false);
    };
    let result = request.run(port);
    writer.take_write_result(result, now)
}

fn activate_tab(
    port: &dyn SessionFilePort,
    tabs: &mut Tabs,
    id: TabId,
) -> Result<Option<TabIssue>, RestoreSessionError> {
    let Some(request) = take_activation(tabs, id)? else {
        return Ok(None);
    };
    apply_activation(tabs, request.run())?;
    let Some(check) = take_check(tabs, id)? else {
        return Ok(None);
    };
    let checked = check.run(port);
    let issue = checked.issue().cloned();
    apply_check(tabs, checked)?;
    Ok(issue)
}

fn ensure_active_tab(
    port: &dyn SessionFilePort,
    tabs: &mut Tabs,
) -> Result<(), RestoreSessionError> {
    if let Some(id) = tabs.active() {
        let _ = activate_tab(port, tabs, id)?;
    }
    Ok(())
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
    let session = restore(&port).unwrap();
    assert!(session.notice().is_none());
    assert_eq!(session.tab_count(), 1);
    assert!(session.reports().is_empty());
    let mut tabs = Tabs::new();
    let ids = session.install(&mut tabs).unwrap();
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
    let mut session = WriteSession::with_debounce(Duration::from_millis(100));
    session.schedule_save(Duration::from_millis(0));
    assert!(session.is_pending());
    assert!(!write_due(&mut session, &port, &tabs, Duration::from_millis(99)).unwrap());
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(100)).unwrap());
    (port, tabs)
}

#[test]
fn round_trip_restores_order_active_and_unsaved_metadata() {
    let (port, _) = round_trip_port();
    let restored = restore(&port).unwrap();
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
    let restored = restore(&port).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&mut into).unwrap();
    assert_eq!(into.active(), Some(ids[1]));
    assert_eq!(into.len(), 3);
    assert!(into.tab(ids[0]).unwrap().is_pending());
    assert!(!into.tab(ids[1]).unwrap().is_pending());
    assert!(into.tab(ids[1]).unwrap().content().as_game().is_none());
}

#[test]
fn round_trip_activation_preserves_orientation_selection_and_tree() {
    let (port, _) = round_trip_port();
    let restored = restore(&port).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&mut into).unwrap();
    let _ = activate_tab(&port, &mut into, ids[0]).unwrap();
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
        names: Vec::new(),
    };
    store(&port, &file);
    let restored = restore(&port).unwrap();
    let mut tabs = Tabs::new();
    restored.install(&mut tabs).unwrap();
    assert!(tabs.tab(tabs.tabs()[1].id()).unwrap().is_pending());
    let mut session = WriteSession::with_debounce(Duration::from_millis(10));
    session.schedule_save(Duration::from_millis(0));
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(10)).unwrap());
    let again = restore(&port).unwrap();
    let mut into = Tabs::new();
    let ids = again.install(&mut into).unwrap();
    let _ = activate_tab(&port, &mut into, ids[1]).unwrap();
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
        names: Vec::new(),
    };
    store(&port, &file);
    let restored = restore(&port).unwrap();
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    assert!(tabs.tab(ids[1]).unwrap().is_pending());
    tabs.close_discard(ids[1]).unwrap();
    let reopened = tabs.reopen_closed().unwrap();
    assert!(tabs.tab(reopened).unwrap().is_pending());
    let _ = activate_tab(&port, &mut tabs, reopened).unwrap();
    let game = tabs.tab(reopened).unwrap().content().as_game().unwrap();
    assert_eq!(game.tree(), &parse_game("1. d4 *").tree);
}

#[test]
fn debounce_takes_the_snapshot_when_due_and_stores_current_text() {
    let port = FakePort::default();
    let mut session = WriteSession::with_debounce(Duration::from_millis(100));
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
    assert!(!write_due(&mut session, &port, &tabs, Duration::from_millis(99)).unwrap());
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(100)).unwrap());
    assert_eq!(port.write_count(), 1);
    let restored = restore(&port).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&mut into).unwrap();
    let _ = activate_tab(&port, &mut into, ids[0]).unwrap();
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
    let mut session = WriteSession::with_debounce(Duration::from_millis(100));
    let tabs = Tabs::new();
    session.schedule_save(Duration::from_millis(0));
    port.fail_write.store(true, Ordering::SeqCst);
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(100)).is_err());
    assert!(session.is_pending());
    assert!(!write_due(&mut session, &port, &tabs, Duration::from_millis(150)).unwrap());
    assert!(!write_due(&mut session, &port, &tabs, Duration::from_millis(199)).unwrap());
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(200)).is_ok());
    assert_eq!(port.write_count(), 0);
    port.fail_write.store(false, Ordering::SeqCst);
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(400)).unwrap());
    assert_eq!(port.write_count(), 1);
    assert!(!session.is_pending());
}

#[test]
fn flush_writes_immediately_and_clears_pending_work() {
    let port = FakePort::default();
    let mut session = WriteSession::with_debounce(Duration::from_millis(100));
    let mut tabs = Tabs::new();
    tabs.open_new(TabContent::Start);
    session.schedule_save(Duration::from_millis(0));
    session.flush(&port, &tabs, &HashMap::new()).unwrap();
    assert!(!session.is_pending());
    assert_eq!(port.write_count(), 1);
    let restored = restore(&port).unwrap();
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
        let session = restore(&port).unwrap();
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
        restore(&failing_backup),
        Err(RestoreSessionError::Backup { .. })
    ));
    let failing_read = FakePort::default();
    failing_read.fail_read.store(true, Ordering::SeqCst);
    assert!(matches!(
        restore(&failing_read),
        Err(RestoreSessionError::Io { .. })
    ));
}

#[test]
fn newer_session_files_are_moved_aside_and_replaced_by_this_run() {
    let original = br#"{"version":99,"tabs":[{"future":true}],"active":5}"#.to_vec();
    let port = FakePort::with_session(&original);
    let restored = restore(&port).unwrap();
    let backup = PathBuf::from("tabs.json.newer-v99-1");
    assert_eq!(
        restored.notice(),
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
    restored.install(&mut tabs).unwrap();
    let mut session = WriteSession::with_debounce(Duration::from_millis(10));
    session.schedule_save(Duration::from_millis(0));
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(100)).unwrap());
    assert_eq!(port.write_count(), 1);
    let written = String::from_utf8(port.session_bytes().unwrap()).unwrap();
    assert!(written.contains("\"version\": 1"));
    assert_ne!(port.session_bytes().unwrap(), original);
}

#[test]
fn damaged_active_and_empty_tab_lists_are_repaired() {
    let port = FakePort::with_session(br#"{"version":1,"tabs":[],"active":99}"#);
    let session = restore(&port).unwrap();
    assert_eq!(session.tab_count(), 1);
    assert!(session.tabs()[0].start);
    let port = FakePort::with_session(
        br#"{"version":1,"tabs":[{"title":"A","content":"Start"}],"active":99}"#,
    );
    let session = restore(&port).unwrap();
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
        names: Vec::new(),
    }
}

#[test]
fn file_metadata_is_checked_without_hashing_at_restore() {
    let port = issue_port();
    store(&port, &issue_file());
    let session = restore(&port).unwrap();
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
        names: Vec::new(),
    };
    store(&port, &file);
    let session = restore(&port).unwrap();
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
    assert!(session.reports().is_empty());
    assert!(!session.tabs()[0].unsaved);
    let mut tabs = Tabs::new();
    let ids = session.install(&mut tabs).unwrap();
    let issue = activate_tab(&port, &mut tabs, ids[0]).unwrap();
    assert!(issue.is_none());
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 1);
    let game = tabs.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(!game.is_unsaved());
}

#[test]
fn file_issues_keep_the_unsaved_text_separate_from_unsaved_state() {
    let port = issue_port();
    store(&port, &issue_file());
    let session = restore(&port).unwrap();
    assert!(!session.tabs()[1].unsaved);
    assert!(session.tabs()[1].issue.is_some());
    let mut tabs = Tabs::new();
    let ids = session.install(&mut tabs).unwrap();
    let _ = activate_tab(&port, &mut tabs, ids[1]).unwrap();
    let game = tabs.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(!game.is_unsaved());
    assert_eq!(game.tree(), &parse_game("1. e4 {unsaved text} *").tree);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 1);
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
        names: Vec::new(),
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
    let session = restore(&port).unwrap();
    assert_eq!(session.tab_count(), 200);
    let mut tabs = Tabs::new();
    let ids = session.install(&mut tabs).unwrap();
    assert_eq!(tabs.len(), 200);
    assert_eq!(tabs.active(), Some(ids[100]));
    assert_only_index_is_loaded(&tabs, &ids, usize::MAX);
    assert_eq!(port.meta_checks.load(Ordering::SeqCst), 5);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
    activate_two_tabs(&port, &mut tabs, &ids);
}

fn activate_two_tabs(port: &FakePort, tabs: &mut Tabs, ids: &[TabId]) {
    let _ = activate_tab(port, tabs, ids[100]).unwrap();
    let active = tabs.tab(ids[100]).unwrap().content().as_game().unwrap();
    assert_eq!(active.tree().tags()[0].value, "T100");
    assert_only_index_is_loaded(tabs, ids, 100);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 1);
    let _ = activate_tab(port, tabs, ids[150]).unwrap();
    let game = tabs.tab(ids[150]).unwrap().content().as_game().unwrap();
    assert_eq!(game.tree().tags()[0].value, "T150");
    assert!(tabs.tab(ids[149]).unwrap().is_pending());
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 2);
}

#[test]
fn activation_of_unknown_or_new_tabs_and_emptied_tabs_is_handled() {
    let port = FakePort::default();
    let restored = restore(&port).unwrap();
    let mut tabs = Tabs::new();
    restored.install(&mut tabs).unwrap();
    let ghost = {
        let mut other = Tabs::new();
        let mut last = other.open_new(TabContent::Start);
        for _ in 0..20 {
            last = other.open_new(TabContent::Start);
        }
        last
    };
    assert!(take_activation(&mut tabs, ghost).is_err());
    tabs.clear();
    ensure_active_tab(&port, &mut tabs).unwrap();
    let fresh = tabs.open_new(TabContent::Start);
    let _ = activate_tab(&port, &mut tabs, fresh).unwrap();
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
        select_end: false,
        issue: None,
    }));
    let mut session = WriteSession::with_debounce(Duration::from_millis(10));
    session.schedule_save(Duration::from_millis(0));
    assert!(write_due(&mut session, &port, &tabs, Duration::from_millis(10)).unwrap());
    let restored = restore(&port).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&mut into).unwrap();
    let _ = activate_tab(&port, &mut into, ids[0]).unwrap();
    let game = into.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    assert_eq!(game.tree(), &parse_game("1. e4 *").tree);
}

#[test]
fn default_writer_uses_the_standard_debounce_and_backoff_caps() {
    let port = FakePort::default();
    let mut session = WriteSession::new();
    let tabs = Tabs::new();
    session.schedule_save(Duration::from_millis(0));
    assert!(
        session
            .take_write_request(
                &tabs,
                Duration::from_millis(SESSION_DEBOUNCE_MS - 1),
                &HashMap::new()
            )
            .unwrap()
            .is_none()
    );
    session.flush(&port, &tabs, &HashMap::new()).unwrap();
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
        names: Vec::new(),
    };
    port.failing_stamps
        .lock()
        .unwrap()
        .insert(PathBuf::from("broken.pgn"));
    store(&port, &file);
    let restored = restore(&port).unwrap();
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    let issue = activate_tab(&port, &mut tabs, ids[1]).unwrap();
    assert!(matches!(issue, Some(TabIssue::FileUnreadable { .. })));
    let active = tabs.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(!active.is_unsaved());
    port.stamps.lock().unwrap().remove(Path::new("gone.pgn"));
    let _ = activate_tab(&port, &mut tabs, ids[0]).unwrap();
    let missing = tabs.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(!missing.is_unsaved());
    ensure_active_tab(&port, &mut tabs).unwrap();
}

#[test]
fn installing_restored_tabs_replaces_existing_tabs_and_restores_a_start_tab() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    tabs.open_new(TabContent::Start);
    let ids = restore(&port).unwrap().install(&mut tabs).unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(tabs.len(), 1);
    assert!(matches!(
        tabs.tab(ids[0]).unwrap().content(),
        TabContent::Start
    ));
}

#[test]
fn activation_of_a_pending_file_with_failing_hash_reports_unreadable() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    port.failing_stamps
        .lock()
        .unwrap()
        .insert(PathBuf::from("f.pgn"));
    let mut tabs = Tabs::new();
    tabs.clear();
    let id = tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::File(file_place("f.pgn", 0, saved)),
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        select_end: false,
        issue: None,
    }));
    let request = take_activation(&mut tabs, id).unwrap().unwrap();
    assert!(apply_activation(&mut tabs, request.run()).unwrap());
    let checked = take_check(&tabs, id).unwrap().unwrap().run(&port);
    assert!(matches!(
        checked.issue(),
        Some(TabIssue::FileUnreadable { .. })
    ));
    assert!(apply_check(&mut tabs, checked).unwrap());
}

#[test]
fn session_write_io_does_not_run_on_the_calling_thread() {
    let port = FakePort::default();
    let mut session = WriteSession::with_debounce(Duration::from_millis(10));
    let tabs = Tabs::new();
    session.schedule_save(Duration::from_millis(0));
    let request = session
        .take_write_request(&tabs, Duration::from_millis(10), &HashMap::new())
        .unwrap()
        .unwrap();
    let main = std::thread::current().id();
    let result = std::thread::scope(|scope| scope.spawn(|| request.run(&port)).join().unwrap());
    assert_ne!(*port.write_thread.lock().unwrap(), Some(main));
    session
        .take_write_result(result, Duration::from_millis(10))
        .unwrap();
}

#[test]
fn activation_hash_io_does_not_run_on_the_calling_thread() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let touched = FileStamp::new(10, Some(2), [1; 32]);
    port.set_stamp("same.pgn", touched);
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![file_tab("1. e4 *", "same.pgn", 0, saved)],
        active: 0,
        names: Vec::new(),
    };
    store(&port, &file);
    let restored = restore(&port).unwrap();
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    let request = take_activation(&mut tabs, ids[0]).unwrap().unwrap();
    assert!(apply_activation(&mut tabs, request.run()).unwrap());
    let check = take_check(&tabs, ids[0]).unwrap().unwrap();
    let main = std::thread::current().id();
    let checked = std::thread::scope(|scope| scope.spawn(|| check.run(&port)).join().unwrap());
    assert_ne!(*port.hash_thread.lock().unwrap(), Some(main));
    assert!(apply_check(&mut tabs, checked).unwrap());
}

#[test]
fn session_change_during_a_write_keeps_the_writer_pending_for_the_newer_snapshot() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    tabs.clear();
    let game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    let id = tabs.open(TabContent::game(game));
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    writer.schedule_save(Duration::from_millis(0));
    let first = writer
        .take_write_request(&tabs, Duration::from_millis(10), &HashMap::new())
        .unwrap()
        .unwrap();
    assert_eq!(first.revision(), 1);
    {
        let game = tabs
            .tab_mut(id)
            .unwrap()
            .content_mut()
            .as_game_mut()
            .unwrap();
        game.set_comment(game.selected(), "newer work").unwrap();
    }
    writer.schedule_save(Duration::from_millis(10));
    let result = first.run(&port);
    assert!(
        writer
            .take_write_result(result, Duration::from_millis(10))
            .unwrap()
    );
    assert!(writer.is_pending());
    assert!(
        writer
            .take_write_request(&tabs, Duration::from_millis(19), &HashMap::new())
            .unwrap()
            .is_none()
    );
    let second = writer
        .take_write_request(&tabs, Duration::from_millis(20), &HashMap::new())
        .unwrap()
        .unwrap();
    assert_eq!(second.revision(), 2);
    let result = second.run(&port);
    assert!(
        writer
            .take_write_result(result, Duration::from_millis(20))
            .unwrap()
    );
    assert!(!writer.is_pending());
    let written = String::from_utf8(port.session_bytes().unwrap()).unwrap();
    assert!(written.contains("newer work"));
}

#[test]
fn results_of_an_older_or_unknown_request_are_ignored() {
    let port = FakePort::default();
    let tabs = Tabs::new();
    let mut other = WriteSession::with_debounce(Duration::from_millis(10));
    let foreign_result = other
        .take_flush_request(&tabs, &HashMap::new())
        .unwrap()
        .run(&port);
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    writer.schedule_save(Duration::from_millis(0));
    let request = writer
        .take_write_request(&tabs, Duration::from_millis(10), &HashMap::new())
        .unwrap()
        .unwrap();
    let result = request.run(&port);
    assert!(
        !writer
            .take_write_result(foreign_result, Duration::from_millis(10))
            .unwrap()
    );
    assert!(writer.is_pending());
    assert!(
        writer
            .take_write_result(result, Duration::from_millis(10))
            .unwrap()
    );
    assert!(!writer.is_pending());
}

#[test]
fn sendable_session_and_activation_requests_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<super::SessionWriteRequest>();
    assert_send::<super::SessionWriteResult>();
    assert_send::<super::ActivateTab>();
    assert_send::<super::ActivatedTab>();
    assert_send::<super::CheckTab>();
    assert_send::<super::CheckedTab>();
}

#[test]
fn flush_snapshot_is_taken_without_io_and_result_clears_pending_work() {
    let port = FakePort::default();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(100));
    let mut tabs = Tabs::new();
    tabs.open_new(TabContent::Start);
    writer.schedule_save(Duration::from_millis(0));
    let request = writer.take_flush_request(&tabs, &HashMap::new()).unwrap();
    assert_eq!(port.write_count(), 0);
    let result = request.run(&port);
    writer
        .take_write_result(result, Duration::from_millis(0))
        .unwrap();
    assert_eq!(port.write_count(), 1);
    assert!(!writer.is_pending());
}

#[test]
fn flush_reports_port_errors_even_after_an_earlier_reported_failure() {
    let port = FakePort::default();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(100));
    let tabs = Tabs::new();
    writer.schedule_save(Duration::from_millis(0));
    port.fail_write.store(true, Ordering::SeqCst);
    assert!(write_due(&mut writer, &port, &tabs, Duration::from_millis(100)).is_err());
    assert!(write_due(&mut writer, &port, &tabs, Duration::from_millis(200)).is_ok());
    assert!(matches!(
        writer.flush(&port, &tabs, &HashMap::new()),
        Err(RestoreSessionError::Io { .. })
    ));
}

#[test]
fn empty_tab_list_snapshot_and_default_writer_store_a_start_tab() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    tabs.clear();
    let mut writer: WriteSession = Default::default();
    let request = writer.take_flush_request(&tabs, &HashMap::new()).unwrap();
    let result = request.run(&port);
    writer
        .take_write_result(result, Duration::from_millis(0))
        .unwrap();
    let restored = restore(&port).unwrap();
    assert_eq!(restored.tab_count(), 1);
    assert!(restored.tabs()[0].start);
    assert_eq!(restored.tabs()[0].title, TabTitle::Start);
}

#[test]
fn a_failed_flush_leaves_work_pending_for_a_later_request() {
    let port = FakePort::default();
    port.fail_write.store(true, Ordering::SeqCst);
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    let tabs = Tabs::new();
    writer.schedule_save(Duration::from_millis(0));
    assert!(writer.flush(&port, &tabs, &HashMap::new()).is_err());
    assert!(writer.is_pending());
    port.fail_write.store(false, Ordering::SeqCst);
    let request = writer
        .take_write_request(&tabs, Duration::from_millis(0), &HashMap::new())
        .unwrap()
        .unwrap();
    let result = request.run(&port);
    assert!(
        writer
            .take_write_result(result, Duration::from_millis(0))
            .unwrap()
    );
    assert!(!writer.is_pending());
}

#[test]
fn activation_requests_expose_ids_and_apply_once_to_a_changed_file() {
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let port = FakePort::default();
    port.set_stamp("changed.pgn", FileStamp::new(10, Some(2), [2; 32]));
    let mut tabs = Tabs::new();
    tabs.clear();
    let id = tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::File(file_place("changed.pgn", 0, saved)),
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        select_end: false,
        issue: None,
    }));
    let first = take_activation(&mut tabs, id).unwrap().unwrap();
    assert_eq!(first.tab_id(), id);
    let second = take_activation(&mut tabs, id).unwrap().unwrap();
    let result = first.run();
    assert_eq!(result.tab_id(), id);
    assert!(apply_activation(&mut tabs, result).unwrap());
    let checked = take_check(&tabs, id).unwrap().unwrap();
    assert_eq!(checked.tab_id(), id);
    let checked = checked.run(&port);
    assert!(matches!(
        checked.issue(),
        Some(TabIssue::FileChanged { .. })
    ));
    assert!(apply_check(&mut tabs, checked).unwrap());
    let late = second.run();
    assert!(!apply_activation(&mut tabs, late).unwrap());
}

#[test]
fn activation_requests_resolve_non_file_missing_and_unknown_tab_results() {
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let port = FakePort::default();
    let mut ghost_tabs = Tabs::new();
    let ghost = ghost_tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. d4 *".into(),
        origin: GameOrigin::New,
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        select_end: false,
        issue: None,
    }));
    let request = take_activation(&mut ghost_tabs, ghost).unwrap().unwrap();
    let result = request.run();
    assert!(take_check(&ghost_tabs, ghost).unwrap().is_none());
    let mut empty = Tabs::new();
    empty.clear();
    assert!(matches!(
        apply_activation(&mut empty, result),
        Err(crate::arrange_tabs::ArrangeTabsError::UnknownTab(_))
    ));
    let mut missing_tabs = Tabs::new();
    missing_tabs.clear();
    let missing = missing_tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. c4 *".into(),
        origin: GameOrigin::File(file_place("missing.pgn", 0, saved)),
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        select_end: false,
        issue: None,
    }));
    let request = take_activation(&mut missing_tabs, missing)
        .unwrap()
        .unwrap();
    assert!(apply_activation(&mut missing_tabs, request.run()).unwrap());
    let checked = take_check(&missing_tabs, missing)
        .unwrap()
        .unwrap()
        .run(&port);
    assert!(matches!(
        checked.issue(),
        Some(TabIssue::FileMissing { .. })
    ));
    assert!(apply_check(&mut missing_tabs, checked).unwrap());
}

#[test]
fn encoding_failure_of_a_snapshot_is_an_error_and_keeps_the_writer_pending() {
    let port = FakePort::default();
    let mut game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    game.set_origin(GameOrigin::File(file_place("bad\0.pgn", 0, stamp(1))));
    let mut tabs = Tabs::new();
    tabs.clear();
    tabs.open(TabContent::game(game));
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    writer.schedule_save(Duration::from_millis(0));
    assert!(matches!(
        writer.take_write_request(&tabs, Duration::from_millis(10), &HashMap::new()),
        Err(RestoreSessionError::Encode { .. })
    ));
    assert!(writer.is_pending());
    assert!(matches!(
        writer.take_flush_request(&tabs, &HashMap::new()),
        Err(RestoreSessionError::Encode { .. })
    ));
    assert_eq!(port.write_count(), 0);
}

#[test]
fn backoff_doubles_up_to_the_cap() {
    let port = FakePort::default();
    let tabs = Tabs::new();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    port.fail_write.store(true, Ordering::SeqCst);
    writer.schedule_save(Duration::from_millis(0));
    assert!(write_due(&mut writer, &port, &tabs, Duration::from_millis(10)).is_err());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(29)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(30)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(69)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(70)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(129)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(130)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(189)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(190)).unwrap());
}

#[test]
fn success_resets_the_failure_streak_and_backoff() {
    let port = FakePort::default();
    let tabs = Tabs::new();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    port.fail_write.store(true, Ordering::SeqCst);
    writer.schedule_save(Duration::from_millis(0));
    assert!(write_due(&mut writer, &port, &tabs, Duration::from_millis(10)).is_err());
    port.fail_write.store(false, Ordering::SeqCst);
    assert!(write_due(&mut writer, &port, &tabs, Duration::from_millis(30)).unwrap());
    assert!(!writer.is_pending());
    port.fail_write.store(true, Ordering::SeqCst);
    writer.schedule_save(Duration::from_millis(100));
    assert!(write_due(&mut writer, &port, &tabs, Duration::from_millis(110)).is_err());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(129)).unwrap());
    assert!(!write_due(&mut writer, &port, &tabs, Duration::from_millis(130)).unwrap());
}

#[test]
fn activation_parses_without_hashing_the_file() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let touched = FileStamp::new(10, Some(2), [1; 32]);
    port.set_stamp("same.pgn", touched);
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![file_tab("1. e4 *", "same.pgn", 0, saved)],
        active: 0,
        names: Vec::new(),
    };
    store(&port, &file);
    let restored = restore(&port).unwrap();
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    let request = take_activation(&mut tabs, ids[0]).unwrap().unwrap();
    let result = request.run();
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 0);
    assert!(apply_activation(&mut tabs, result).unwrap());
    let checked = take_check(&tabs, ids[0]).unwrap().unwrap().run(&port);
    assert_eq!(port.hash_checks.load(Ordering::SeqCst), 1);
    assert!(checked.issue().is_none());
    assert!(apply_check(&mut tabs, checked).unwrap());
}

#[test]
fn a_stale_file_check_does_not_restore_an_issue_after_a_newer_save() {
    let port = FakePort::default();
    port.set_stamp("same.pgn", stamp(1));
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    let mut tabs = Tabs::new();
    tabs.clear();
    let id = tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::File(file_place("same.pgn", 0, saved)),
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        select_end: false,
        issue: None,
    }));
    let check = take_check(&tabs, id).unwrap().unwrap();
    let checked = check.run(&port);
    let newer = crate::locate_game::FilePlace {
        path: PathBuf::from("same.pgn"),
        index: 0,
        key: GameKey::of_text("1. e4 *"),
        stamp: stamp(2),
    };
    let update = crate::locate_game::SavedUpdate {
        revision: kingfisher_domain::edit_tree::Revision::from(0),
        place: newer,
        order: crate::locate_game::WriteOrder::new(1),
    };
    tabs.apply_saved(id, &update);
    assert!(!apply_check(&mut tabs, checked).unwrap());
}

#[test]
fn a_check_with_the_same_content_clears_a_game_issue() {
    let port = FakePort::default();
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    port.set_stamp("same.pgn", stamp(1));
    let mut game = EditedGame::from_restored(
        parse_game("1. e4 *").tree,
        GameOrigin::File(file_place("same.pgn", 0, saved)),
        false,
    );
    game.set_file_issue(Some(TabIssue::FileMissing {
        path: PathBuf::from("same.pgn"),
    }));
    let mut tabs = Tabs::new();
    tabs.clear();
    let id = tabs.open(TabContent::game(game));
    assert!(tabs.needs_decision());
    let checked = take_check(&tabs, id).unwrap().unwrap().run(&port);
    assert!(checked.issue().is_none());
    assert!(apply_check(&mut tabs, checked).unwrap());
    assert!(!tabs.needs_decision());
}

#[test]
fn check_requests_ignore_start_tabs_and_update_pending_tabs() {
    let port = FakePort::default();
    port.set_stamp("same.pgn", stamp(1));
    let mut tabs = Tabs::new();
    let start = tabs.active().unwrap();
    assert!(take_check(&tabs, start).unwrap().is_none());
    let saved = FileStamp::new(10, Some(1), [1; 32]);
    tabs.clear();
    let id = tabs.open_new(TabContent::pending(PendingGame {
        pgn: "1. e4 *".into(),
        origin: GameOrigin::File(file_place("same.pgn", 0, saved)),
        orientation: Orientation::White,
        selected: Vec::new(),
        unsaved: false,
        select_end: false,
        issue: Some(TabIssue::FileMissing {
            path: PathBuf::from("same.pgn"),
        }),
    }));
    let check = take_check(&tabs, id).unwrap().unwrap();
    assert_eq!(check.tab_id(), id);
    let checked = check.run(&port);
    assert_eq!(checked.tab_id(), id);
    assert!(checked.issue().is_none());
    assert!(apply_check(&mut tabs, checked).unwrap());
    assert!(
        tabs.tabs()[0]
            .content()
            .as_pending()
            .unwrap()
            .issue
            .is_none()
    );
}

#[test]
fn an_older_request_result_does_not_clear_a_newer_request_in_flight() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    tabs.clear();
    let game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    let id = tabs.open(TabContent::game(game));
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    writer.schedule_save(Duration::from_millis(0));
    let slow = writer
        .take_write_request(&tabs, Duration::from_millis(10), &HashMap::new())
        .unwrap()
        .unwrap();
    {
        let game = tabs
            .tab_mut(id)
            .unwrap()
            .content_mut()
            .as_game_mut()
            .unwrap();
        game.set_comment(game.selected(), "newer").unwrap();
    }
    let flush = writer.take_flush_request(&tabs, &HashMap::new()).unwrap();
    let slow_result = slow.run(&port);
    assert!(
        !writer
            .take_write_result(slow_result, Duration::from_millis(10))
            .unwrap()
    );
    let flush_result = flush.run(&port);
    assert!(
        writer
            .take_write_result(flush_result, Duration::from_millis(10))
            .unwrap()
    );
    assert!(!writer.is_pending());
}

#[test]
fn session_deadline_reports_debounce_retry_and_in_flight_and_can_be_abandoned() {
    let _port = FakePort::default();
    let tabs = Tabs::new();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(100));
    assert_eq!(writer.deadline(), None);
    writer.schedule_save(Duration::from_millis(20));
    assert_eq!(writer.deadline(), Some(Duration::from_millis(120)));
    let _request = writer
        .take_write_request(&tabs, Duration::from_millis(120), &HashMap::new())
        .unwrap()
        .unwrap();
    assert_eq!(writer.deadline(), None);
    writer.abandon_in_flight();
    assert_eq!(writer.deadline(), Some(Duration::ZERO));
    let failing = port_with_failure();
    let request = writer
        .take_write_request(&tabs, Duration::from_millis(120), &HashMap::new())
        .unwrap()
        .unwrap();
    let result = request.run(&failing);
    assert!(
        writer
            .take_write_result(result, Duration::from_millis(150))
            .is_err()
    );
    assert_eq!(writer.deadline(), Some(Duration::from_millis(250)));
}

fn port_with_failure() -> impl SessionFilePort {
    struct FailingPort;
    impl SessionFilePort for FailingPort {
        fn read_session(&self) -> Result<Option<Vec<u8>>, RestoreSessionError> {
            Ok(None)
        }
        fn quarantine_session(
            &self,
            _reason: crate::restore_session::QuarantineReason,
        ) -> Result<PathBuf, RestoreSessionError> {
            Err(RestoreSessionError::Io {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("backup"),
            })
        }
        fn write_session(&self, _bytes: &[u8]) -> Result<(), RestoreSessionError> {
            Err(RestoreSessionError::Io {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("write"),
            })
        }
        fn file_meta(
            &self,
            _path: &std::path::Path,
        ) -> Result<Option<crate::restore_session::FileMeta>, RestoreSessionError> {
            Ok(None)
        }
        fn file_stamp(
            &self,
            _path: &std::path::Path,
        ) -> Result<Option<crate::locate_game::FileStamp>, RestoreSessionError> {
            Ok(None)
        }
    }
    FailingPort
}

#[test]
fn a_fresh_writer_has_no_due_request() {
    let port = FakePort::default();
    let tabs = Tabs::new();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    assert!(
        writer
            .take_write_request(&tabs, Duration::ZERO, &HashMap::new())
            .unwrap()
            .is_none()
    );
    assert_eq!(port.write_count(), 0);
}

#[test]
fn a_request_number_is_written_at_most_once() {
    let port = FakePort::default();
    let tabs = Tabs::new();
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    writer.schedule_save(Duration::from_millis(0));
    let request = writer
        .take_write_request(&tabs, Duration::from_millis(10), &HashMap::new())
        .unwrap()
        .unwrap();
    request.write_ordered(&port).unwrap();
    request.write_ordered(&port).unwrap();
    assert_eq!(port.write_count(), 1);
}

#[test]
fn an_older_request_run_after_a_newer_one_is_skipped() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    tabs.clear();
    let game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    let id = tabs.open(TabContent::game(game));
    let mut writer = WriteSession::with_debounce(Duration::from_millis(10));
    writer.schedule_save(Duration::from_millis(0));
    let slow = writer
        .take_write_request(&tabs, Duration::from_millis(10), &HashMap::new())
        .unwrap()
        .unwrap();
    {
        let game = tabs
            .tab_mut(id)
            .unwrap()
            .content_mut()
            .as_game_mut()
            .unwrap();
        game.set_comment(game.selected(), "newest").unwrap();
    }
    let flush = writer.take_flush_request(&tabs, &HashMap::new()).unwrap();
    flush.run(&port);
    slow.run(&port);
    assert_eq!(port.write_count(), 1);
    assert!(
        String::from_utf8(port.session_bytes().unwrap())
            .unwrap()
            .contains("newest")
    );
}

#[test]
fn activity_tab_round_trips_its_game_orientation_and_last_move() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    let id = tabs.active().expect("start tab");
    tabs.replace_content(id, TabContent::Activity(ActivityKind::PlayEngine))
        .unwrap();
    let mut games = HashMap::new();
    games.insert(
        id,
        ActivityGame {
            pgn: "1. e4 e5 2. Nf3 *".into(),
            orientation: Orientation::Black,
        },
    );
    let mut writer = WriteSession::new();
    let request = writer.take_flush_request(&tabs, &games).unwrap();
    let result = request.run(&port);
    writer.take_write_result(result, Duration::ZERO).unwrap();
    let raw = port.session_bytes().expect("session written");
    let stored: StoredFile = serde_json::from_slice(&raw).unwrap();
    assert_eq!(
        stored.tabs,
        vec![StoredContent::Activity {
            kind: "play_engine".into(),
            pgn: Some("1. e4 e5 2. Nf3 *".into()),
            orientation: Orientation::Black,
        }]
    );
    let restored = restore(&port).unwrap();
    let info = restored.tabs();
    assert_eq!(info[0].title, TabTitle::NewGame);
    assert!(info[0].unsaved);
    let mut target = Tabs::new();
    let ids = restored.install(&mut target).unwrap();
    assert!(matches!(
        target.tab(ids[0]).unwrap().content(),
        TabContent::Pending(pending) if pending.select_end && pending.orientation == Orientation::Black
    ));
    let issue = activate_tab(&port, &mut target, ids[0]).unwrap();
    assert!(issue.is_none());
    let game = target.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert_eq!(game.origin(), &GameOrigin::New);
    assert!(game.is_unsaved());
    assert_eq!(game.orientation(), Orientation::Black);
    assert_eq!(game.tree().main_line().count(), 4);
    assert_eq!(game.selected_path(), vec![0, 0, 0]);
}

#[test]
fn unknown_activity_with_a_game_restores_as_game_and_without_game_is_skipped() {
    let raw = br#"{
      "version": 1,
      "tabs": [
        {"Activity": {"kind": "future_kind", "pgn": "1. d4 d5 *"}},
        {"Activity": {"kind": "future_kind"}},
        "Start"
      ],
      "active": 0
    }"#;
    let port = FakePort::with_session(raw);
    let restored = restore(&port).unwrap();
    assert_eq!(restored.tab_count(), 2);
    assert_eq!(restored.tabs()[0].index, 0);
    assert_eq!(restored.tabs()[1].title, TabTitle::Start);
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs.active(), Some(ids[0]));
    assert!(matches!(
        tabs.tab(ids[0]).unwrap().content(),
        TabContent::Pending(pending)
            if pending.orientation == Orientation::White && pending.select_end
    ));
    activate_tab(&port, &mut tabs, ids[0]).unwrap();
    let game = tabs.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert_eq!(game.tree().main_line().count(), 3);
    assert_eq!(game.selected_path(), vec![0, 0]);
    assert_eq!(game.orientation(), Orientation::White);
}

#[test]
fn activity_tab_without_game_stores_only_its_kind_and_orientation() {
    let port = FakePort::default();
    let mut tabs = Tabs::new();
    let id = tabs.active().expect("start tab");
    tabs.replace_content(id, TabContent::Activity(ActivityKind::PlayEngine))
        .unwrap();
    let mut writer = WriteSession::new();
    let request = writer.take_flush_request(&tabs, &HashMap::new()).unwrap();
    let result = request.run(&port);
    writer.take_write_result(result, Duration::ZERO).unwrap();
    let raw = port.session_bytes().expect("session written");
    let stored: StoredFile = serde_json::from_slice(&raw).unwrap();
    assert_eq!(
        stored.tabs,
        vec![StoredContent::Activity {
            kind: "play_engine".into(),
            pgn: None,
            orientation: Orientation::White,
        }]
    );
    let restored = restore(&port).unwrap();
    assert_eq!(
        restored.tabs()[0].title,
        TabTitle::Activity(ActivityKind::PlayEngine)
    );
    let mut target = Tabs::new();
    let ids = restored.install(&mut target).unwrap();
    assert!(matches!(
        target.tab(ids[0]).unwrap().content(),
        TabContent::Activity(ActivityKind::PlayEngine)
    ));
}

#[test]
fn activity_game_captures_a_tree_as_pgn_with_its_orientation() {
    let tree = parse_game("1. e4 e5 *").tree;
    let game = ActivityGame::from_tree(tree, Orientation::Black);
    assert_eq!(game.orientation, Orientation::Black);
    assert!(game.pgn.contains("e4"), "{}", game.pgn);
    assert!(game.pgn.contains("e5"), "{}", game.pgn);
}

#[test]
fn session_of_only_unknown_activities_restores_one_start_tab_and_clamps_active() {
    let raw = br#"{
      "version": 1,
      "tabs": [
        {"Activity": {"kind": "future_one"}},
        {"Activity": {"kind": "future_two", "pgn": null}}
      ],
      "active": 1
    }"#;
    let port = FakePort::with_session(raw);
    let restored = restore(&port).unwrap();
    assert_eq!(restored.tab_count(), 1);
    assert_eq!(restored.tabs()[0].title, TabTitle::Start);
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(tabs.active(), Some(ids[0]));
    assert!(matches!(
        tabs.tab(ids[0]).unwrap().content(),
        TabContent::Start
    ));
}

#[test]
fn names_of_tabs_survive_a_restart_even_when_a_tab_before_them_is_dropped() {
    let port = FakePort::default();
    port.set_stamp("a.pgn", stamp(1));
    let unknown = StoredContent::Activity {
        kind: "from_the_future".into(),
        pgn: None,
        orientation: Orientation::White,
    };
    let file = StoredFile {
        version: SESSION_VERSION,
        tabs: vec![
            unknown,
            file_tab("1. e4 *", "a.pgn", 0, stamp(1)),
            StoredContent::Start,
        ],
        active: 1,
        names: vec![None, Some("Najdorf".into())],
    };
    store(&port, &file);
    let restored = restore(&port).unwrap();
    let named = crate::arrange_tabs::TabTitle::Named("Najdorf".into());
    assert_eq!(restored.tabs()[0].title, named);
    let mut tabs = Tabs::new();
    let ids = restored.install(&mut tabs).unwrap();
    assert_eq!(tabs.tab(ids[0]).unwrap().title(), named);
    assert_eq!(tabs.tab(ids[1]).unwrap().name(), None);
    let mut session = WriteSession::new();
    session.flush(&port, &tabs, &HashMap::new()).unwrap();
    let again = restore(&port).unwrap();
    assert_eq!(again.tabs()[0].title, named);
    assert_eq!(again.tabs()[1].title, crate::arrange_tabs::TabTitle::Start);
}
