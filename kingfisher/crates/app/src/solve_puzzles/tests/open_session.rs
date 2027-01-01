//! Opening, changing and reopening a puzzle database.

use super::*;

#[test]
fn opening_a_database_remembers_it_and_a_restart_restores_that_path() {
    let store = Arc::new(MemoryStore::new());
    let db = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db.clone(), sessions.clone()).with_store(store.clone());
    let effects = flow.apply(
        PuzzleAction::OpenDatabase(PathBuf::from("/tmp/last.duckdb")),
        Duration::ZERO,
    );
    drive_effects(&mut flow, effects, Duration::ZERO);
    assert_eq!(
        flow.settings().last_database.as_deref(),
        Some(Path::new("/tmp/last.duckdb"))
    );
    assert!(
        store
            .read(SETTINGS_KEY)
            .is_some_and(|text| text.contains("/tmp/last.duckdb"))
    );
    let mut reopened = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let loaded = reopened.load_settings(store.as_ref());
    assert!(!loaded.replaced);
    assert_eq!(
        loaded.settings.last_database.as_deref(),
        Some(Path::new("/tmp/last.duckdb"))
    );
}

#[test]
fn open_request_runs_off_thread_and_releases_handle_on_close_or_stale() {
    let (mut flow, db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let request = flow.request_open(Path::new("/tmp/a.duckdb"), 7);
    assert_eq!(db.opens(), 0);
    assert_eq!(db.alive(), 0);
    flow.apply_open_result(request.run(&Cancel::new())).unwrap();
    assert_eq!(db.opens(), 1);
    assert_eq!(db.alive(), 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/a.duckdb")));

    let stale = flow.request_open(Path::new("/tmp/b.duckdb"), 8);
    let fresh = flow.request_open(Path::new("/tmp/c.duckdb"), 9);
    flow.apply_open_result(stale.run(&Cancel::new())).unwrap();
    assert_eq!(db.alive(), 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/a.duckdb")));
    flow.apply_open_result(fresh.run(&Cancel::new())).unwrap();
    assert_eq!(db.alive(), 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/c.duckdb")));
    flow.close_database();
    assert_eq!(db.alive(), 0);
    assert_eq!(flow.database(), None);
    let _ = sessions;

    let cancel = Cancel::new();
    cancel.cancel();
    let request = flow.request_open(Path::new("/tmp/d.duckdb"), 1);
    assert_eq!(
        flow.apply_open_result(request.run(&cancel)).err(),
        Some(SolvePuzzlesError::Cancelled)
    );
    assert_eq!(db.alive(), 0);
}

#[test]
fn open_errors_are_typed_and_keep_previous_state_until_applied() {
    let (mut flow, db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut flow, "/tmp/ok.duckdb", 1).unwrap();
    db.set_open_error(Some(SolvePuzzlesError::DatabaseNotFound(PathBuf::from(
        "/tmp/missing.duckdb",
    ))));
    let request = flow.request_open(Path::new("/tmp/missing.duckdb"), 2);
    assert!(flow.database().is_some());
    assert_eq!(
        flow.apply_open_result(request.run(&Cancel::new())),
        Err(SolvePuzzlesError::DatabaseNotFound(PathBuf::from(
            "/tmp/missing.duckdb"
        )))
    );
    assert_eq!(flow.database(), Some(Path::new("/tmp/ok.duckdb")));
    db.set_open_error(None);
    *sessions.fail_read.lock().unwrap() = true;
    let request = flow.request_open(Path::new("/tmp/read.duckdb"), 2);
    assert!(matches!(
        flow.apply_open_result(request.run(&Cancel::new())),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    *sessions.fail_read.lock().unwrap() = false;
}

#[test]
fn two_sessions_on_one_database_keep_independent_state() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let db = FakeDatabase::new(items);
    let mut a = SolvePuzzles::new(db.clone(), Arc::new(FakeSessions::default()));
    let mut b = SolvePuzzles::new(db.clone(), Arc::new(FakeSessions::default()));
    open_flow(&mut a, "/tmp/shared.duckdb", 1).unwrap();
    open_flow(&mut b, "/tmp/shared.duckdb", 2).unwrap();
    let _ = fetch_next(&mut a, Duration::ZERO).unwrap();
    let _ = fetch_next(&mut b, Duration::ZERO).unwrap();
    a.submit_move("e7e5", Duration::ZERO).unwrap();
    assert_eq!(
        a.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(b.outcome_for(&PuzzleId::new("p1")), None);
    assert!(matches!(b.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        b.submit_move("e7e5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(db.alive(), 2);
}

#[test]
fn open_result_applies_after_a_later_settings_change() {
    let (mut flow, _db, _sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let request = flow.request_open(Path::new("/tmp/open-race.duckdb"), 1);
    let result = request.run(&Cancel::new());
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    flow.apply_open_result(result).unwrap();
    assert_eq!(flow.database(), Some(Path::new("/tmp/open-race.duckdb")));
}

#[test]
fn newer_open_jobs_and_database_changes_stale_only_matching_jobs() {
    let (mut flow, _db, _sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let first = flow.request_open(Path::new("/tmp/first.duckdb"), 1);
    let second = flow.request_open(Path::new("/tmp/second.duckdb"), 2);
    flow.apply_open_result(first.run(&Cancel::new())).unwrap();
    assert!(flow.database().is_none());
    flow.apply_open_result(second.run(&Cancel::new())).unwrap();
    assert_eq!(flow.database(), Some(Path::new("/tmp/second.duckdb")));

    let late = flow.request_open(Path::new("/tmp/late.duckdb"), 3);
    flow.close_database();
    flow.apply_open_result(late.run(&Cancel::new())).unwrap();
    assert!(flow.database().is_none());

    open_flow(&mut flow, "/tmp/current.duckdb", 4).unwrap();
    let pending = flow.request_next().unwrap();
    let result = pending.run(&Cancel::new());
    flow.close_database();
    assert_eq!(
        flow.apply_next_result(result, Duration::ZERO).unwrap(),
        NextPuzzleApplication::Stale
    );

    open_flow(&mut flow, "/tmp/current.duckdb", 4).unwrap();
    let pending = flow.request_next().unwrap();
    let result = pending.run(&Cancel::new());
    let next_open = flow.request_open(Path::new("/tmp/other.duckdb"), 5);
    flow.apply_open_result(next_open.run(&Cancel::new()))
        .unwrap();
    assert_eq!(
        flow.apply_next_result(result, Duration::ZERO).unwrap(),
        NextPuzzleApplication::Stale
    );
}

fn progress_items() -> Vec<(Puzzle, Vec<String>)> {
    vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]
}

#[test]
fn reopening_the_same_database_continues_from_pending_progress_in_both_job_orders() {
    let path = "/tmp/reopen-same.duckdb";
    // Open job runs before the write job.
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    let open_request = flow.request_open(Path::new(path), 7);
    let write_request = flow.take_flush_request().unwrap().expect("pending write");
    let open_result = open_request.run(&Cancel::new());
    let write_result = write_request.run();
    flow.apply_open_result(open_result).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p1"));
    assert!(flow.take_session_write_result(write_result).unwrap());

    // Write job runs before the open job.
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    let write_request = flow.take_flush_request().unwrap().expect("pending write");
    let open_request = flow.request_open(Path::new(path), 8);
    let write_result = write_request.run();
    let open_result = open_request.run(&Cancel::new());
    assert!(flow.take_session_write_result(write_result).unwrap());
    flow.apply_open_result(open_result).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p1"));

    // The write fails, then the open job reads the old file; the pending state
    // still hands over the newest progress and stays pending for the next save.
    let (mut flow, _db, sessions) = setup(progress_items());
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    *sessions.fail_write.lock().unwrap() = true;
    let write_request = flow.take_flush_request().unwrap().expect("failed write");
    let open_request = flow.request_open(Path::new(path), 9);
    let write_result = write_request.run();
    let open_result = open_request.run(&Cancel::new());
    flow.apply_open_result(open_result).unwrap();
    assert!(flow.take_session_write_result(write_result).is_err());
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p1"));
    assert!(flow.is_session_pending());
    *sessions.fail_write.lock().unwrap() = false;
    let save = flow
        .take_flush_request()
        .unwrap()
        .expect("save restored progress");
    assert!(flow.take_session_write_result(save.run()).unwrap());
    assert!(!flow.is_session_pending());
    let _ = sessions;
}

#[test]
fn deleting_the_old_database_does_not_stale_an_in_flight_open() {
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, "/tmp/old-open.duckdb", 1).unwrap();
    let open_request = flow.request_open(Path::new("/tmp/new-open.duckdb"), 2);
    let delete_request = flow.request_delete().unwrap();
    let delete_result = delete_request.run(&Cancel::new());
    flow.apply_delete_result(delete_result).unwrap();
    flow.apply_open_result(open_request.run(&Cancel::new()))
        .unwrap();
    assert_eq!(flow.database(), Some(Path::new("/tmp/new-open.duckdb")));
}

#[test]
fn disk_newer_format_without_pending_state_is_reported() {
    let (mut flow, _db, sessions) = setup(progress_items());
    let path = "/tmp/newer-disk-only.duckdb";
    sessions.put(Path::new(path), br#"{"version": 12, "future": true}"#);
    open_flow(&mut flow, path, 4).unwrap();
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::NewerFormat { version: 12 })
    );
    assert!(flow.take_flush_request().unwrap().is_none());
}

#[test]
fn opening_another_database_keeps_other_closed_writes_and_delete_keeps_them() {
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, "/tmp/closed-a.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    assert_eq!(flow.closed_sessions.len(), 1);
    open_flow(&mut flow, "/tmp/open-b.duckdb", 2).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/open-c.duckdb", 3).unwrap();
    assert_eq!(flow.closed_sessions.len(), 2);
    let delete = flow.request_delete().unwrap();
    delete.run(&Cancel::new());
    assert_eq!(flow.closed_sessions.len(), 2);
}

#[test]
fn acceptance_no_database_snapshot_is_ready_for_import_and_open() {
    let flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.phase, PuzzleTabPhase::NoDatabase);
    assert!(snapshot.database.is_none());
    assert!(snapshot.board.is_none());
    assert!(snapshot.error.is_none());
    assert_eq!(snapshot.progress, PuzzleProgress::default());
    assert!(snapshot.history.is_empty());
}

#[test]
fn acceptance_restart_preserves_puzzle_filter_numbers_and_failed_save_recovers() {
    let store = Arc::new(MemoryStore::new());
    let sessions = Arc::new(FakeSessions::default());
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let db = FakeDatabase::new(items);
    let mut flow = SolvePuzzles::new(db.clone(), sessions.clone()).with_store(store.clone());
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1100),
        max: Rating::new(1400),
    });
    let effects = flow.apply(PuzzleAction::SetFilter(filter.clone()), Duration::ZERO);
    drive_effects(&mut flow, effects, Duration::ZERO);
    start_tab(&mut flow, "/tmp/accept-restart.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(500),
    );
    next_tab(&mut flow, Duration::from_millis(600));
    let effects = flow.apply(PuzzleAction::SaveNow, Duration::from_millis(700));
    drive_effects(&mut flow, effects, Duration::from_millis(700));
    let before = flow.snapshot();
    assert_eq!(before.board.as_ref().unwrap().id, PuzzleId::new("p2"));
    assert_eq!(before.progress.solved, 1);

    // Reopening reads the same puzzle, filter and numbers.
    let mut reopened = SolvePuzzles::new(db, sessions.clone()).with_store(store.clone());
    let loaded = reopened.load_settings(store.as_ref());
    assert!(!loaded.replaced);
    assert_eq!(reopened.settings().filter(), filter);
    start_tab(
        &mut reopened,
        "/tmp/accept-restart.duckdb",
        Duration::from_millis(1000),
    );
    let restored = reopened.snapshot();
    assert_eq!(restored.board.as_ref().unwrap().id, PuzzleId::new("p2"));
    assert_eq!(restored.filter, filter);
    assert_eq!(restored.progress, before.progress);
    assert_eq!(restored.history.len(), before.history.len());

    // A failed save is visible and retried until the state reaches disk.
    reopened.apply(
        PuzzleAction::SubmitMove("d7d6".into()),
        Duration::from_millis(1050),
    );
    let effects = reopened.apply(PuzzleAction::SaveNow, Duration::from_millis(1100));
    *sessions.fail_write.lock().unwrap() = true;
    drive_effects(&mut reopened, effects, Duration::from_millis(1100));
    let failed = reopened.snapshot();
    assert!(failed.save_error.is_some());
    assert!(failed.can_retry_save);
    assert!(failed.save_pending);
    *sessions.fail_write.lock().unwrap() = false;
    let effects = reopened.apply(PuzzleAction::Timer, Duration::from_millis(1400));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    drive_effects(&mut reopened, effects, Duration::from_millis(1400));
    assert!(reopened.snapshot().save_error.is_none());
    assert!(!reopened.snapshot().save_pending);

    // Closing with a pending write hands out the last bytes and keeps them safe.
    let mut close_flow = SolvePuzzles::new(db2(items_for_close()), sessions.clone());
    start_tab(
        &mut close_flow,
        "/tmp/accept-close.duckdb",
        Duration::from_millis(2000),
    );
    let effects = close_flow.apply(PuzzleAction::Close, Duration::from_millis(2100));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    drive_effects(&mut close_flow, effects, Duration::from_millis(2100));
    let mut third = SolvePuzzles::new(db2(items_for_close()), sessions);
    start_tab(
        &mut third,
        "/tmp/accept-close.duckdb",
        Duration::from_millis(3000),
    );
    assert!(third.snapshot().board.is_some());
}

fn items_for_close() -> Vec<(Puzzle, Vec<String>)> {
    vec![(standard("close", "e2e4 e7e5", 1200), vec![])]
}
