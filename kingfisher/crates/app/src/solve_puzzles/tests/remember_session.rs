//! Answers are kept, also when writing fails or comes late.

use super::*;

fn save_now(flow: &mut SolvePuzzles, sessions: &FakeSessions, now: Duration) {
    while let Some(request) = flow.take_session_write_request(now).unwrap() {
        let result = request.run();
        flow.take_session_write_result(result).unwrap();
        if *sessions.fail_write.lock().unwrap() {
            break;
        }
    }
}

#[test]
fn unreadable_and_newer_session_files_are_handled_on_open() {
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let path = Path::new("/tmp/broken.duckdb");
    sessions.put(path, b"not json");
    open_flow(&mut flow, "/tmp/broken.duckdb", 3).unwrap();
    assert!(matches!(
        flow.notice(),
        Some(SessionNotice::UnreadableFile { backup }) if backup.to_string_lossy().contains("unreadable")
    ));
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );
    assert_eq!(sessions.backups.lock().unwrap().len(), 1);
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();

    let newer = br#"{"version": 9, "anything": true}"#;
    sessions.put(path, newer);
    flow.close_database();
    open_flow(&mut flow, "/tmp/broken.duckdb", 4).unwrap();
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::NewerFormat { version: 9 })
    );
    assert!(flow.take_flush_request().unwrap().is_none());
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::from_millis(10)).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(1));
    assert_eq!(sessions.get(path).unwrap(), newer);
    assert_eq!(sessions.write_count(), 0);
    flow.request_delete().unwrap().run(&Cancel::new());
    assert_eq!(sessions.get(path).unwrap(), newer);

    *sessions.fail_quarantine.lock().unwrap() = true;
    flow.close_database();
    sessions.put(path, b"broken again");
    let request = flow.request_open(path, 1);
    assert!(matches!(
        flow.apply_open_result(request.run(&Cancel::new())),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
}

#[test]
fn corrupt_session_contents_are_quarantined() {
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let path = Path::new("/tmp/corrupt.duckdb");
    let cases: Vec<Vec<u8>> = vec![
        b"[]".to_vec(),
        br#"{"version":1}"#.to_vec(),
        br#"{"version":0}"#.to_vec(),
        br#"{"version":1,"seed":1,"cursor":0,"filter":{"range":{"min":1000,"max":1500},"themes":[]},"results":{}}"#.to_vec(),
    ];
    for bytes in cases {
        sessions.put(path, &bytes);
        flow.close_database();
        open_flow(&mut flow, "/tmp/corrupt.duckdb", 1).unwrap();
        assert!(matches!(
            flow.notice(),
            Some(SessionNotice::UnreadableFile { .. })
        ));
    }
    let bad_moves = br#"{"version":1,"seed":1,"cursor":1,"filter":{"range":{"min":1000,"max":1500},"themes":[]},"results":{},"state":{"kind":"waiting","puzzle":{"id":"p1","fen":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1","moves":"e2e4 e7e5","rating":1200,"rating_deviation":50,"popularity":80,"nb_plays":100},"played":["e2e4","z9z9"],"hint":"none","helped":false}}"#;
    sessions.put(path, bad_moves);
    flow.close_database();
    open_flow(&mut flow, "/tmp/corrupt.duckdb", 1).unwrap();
    assert!(matches!(
        flow.notice(),
        Some(SessionNotice::UnreadableFile { .. })
    ));
}

#[test]
fn session_writes_are_debounced_compact_and_failures_do_not_reject_moves() {
    let items = vec![
        (standard("p1", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    open_flow(&mut flow, "/tmp/write.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(100)).unwrap();
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(100 + SESSION_DEBOUNCE_MS))
    );
    assert!(flow.is_session_pending());
    assert!(
        flow.take_session_write_request(Duration::from_millis(399))
            .unwrap()
            .is_none()
    );
    let request = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    let result = request.run();
    assert!(flow.take_session_write_result(result).unwrap());
    assert!(!flow.is_session_pending());
    assert_eq!(sessions.write_count(), 1);
    let stored = sessions.get(Path::new("/tmp/write.duckdb")).unwrap();
    assert_eq!(
        stored.iter().filter(|byte| **byte == b'\n').count(),
        1,
        "session JSON is compact"
    );
    assert!(String::from_utf8_lossy(&stored).contains("\"version\":1"));

    // A mid-puzzle move marks dirty but does not schedule a write.
    flow.replay().unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    assert!(flow.is_session_pending());
    assert_eq!(flow.session_save_deadline(), None);
    assert!(
        flow.take_session_write_request(Duration::from_secs(10))
            .unwrap()
            .is_none()
    );
    // Closing flushes the latest in-memory state, including the move.
    let flush = flow.take_flush_request().unwrap().unwrap();
    let result = flush.run();
    flow.take_session_write_result(result).unwrap();
    let flushed = String::from_utf8(sessions.get(Path::new("/tmp/write.duckdb")).unwrap()).unwrap();
    assert!(flushed.contains("e7e5"));
    flow.close_database();

    // A failed store keeps the state and reports once; the next change retries.
    open_flow(&mut flow, "/tmp/write.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(1)).unwrap();
    flow.submit_move("e7e6", Duration::from_millis(2)).unwrap();
    *sessions.fail_write.lock().unwrap() = true;
    let failed = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    let failed_result = failed.run();
    assert!(matches!(
        flow.take_session_write_result(failed_result),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(flow.is_session_pending());
    assert_eq!(flow.session_save_deadline(), None);
    // No new change: nothing is written.
    assert!(
        flow.take_session_write_request(Duration::from_secs(5))
            .unwrap()
            .is_none()
    );
    // The move was not rejected; a later change retries and reports success.
    let _ = fetch_next(&mut flow, Duration::from_millis(3)).unwrap();
    let retry = flow
        .take_session_write_request(Duration::from_millis(500))
        .unwrap()
        .unwrap();
    *sessions.fail_write.lock().unwrap() = false;
    let retry_result = retry.run();
    assert!(flow.take_session_write_result(retry_result).unwrap());
    assert!(!flow.is_session_pending());
}

#[test]
fn stale_session_write_results_are_ignored() {
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut flow, "/tmp/stale.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(1)).unwrap();
    let first = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    let second = flow.take_flush_request().unwrap().unwrap();
    let first_result = first.run();
    assert!(!flow.take_session_write_result(first_result).unwrap());
    let second_result = second.run();
    assert!(flow.take_session_write_result(second_result).unwrap());
    assert!(!flow.is_session_pending());
    let _ = sessions;
}

#[test]
fn session_round_trips_all_states_and_keeps_results_after_restart() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
        (standard("p3", "c2c4 c7c5", 1400), vec![]),
    ];
    let (mut flow, db, sessions) = setup(items);
    let path = "/tmp/round.duckdb";
    open_flow(&mut flow, path, 9).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e6", Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(1));
    flow.close_database();

    open_flow(&mut flow, path, 123).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(flow.session().unwrap().seed(), 9);
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("d7d5", Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(2));
    flow.close_database();
    open_flow(&mut flow, path, 1).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Solved(_))));
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    save_now(&mut flow, &sessions, Duration::from_secs(3));
    flow.close_database();
    open_flow(&mut flow, path, 1).unwrap();
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Solved)
    );
    let _ = db;
}

#[test]
fn delete_requests_drop_the_handle_and_report_errors() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, db, sessions) = setup(items);
    let path = Path::new("/tmp/delete.duckdb");
    assert_eq!(
        flow.request_delete().err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    open_flow(&mut flow, "/tmp/delete.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(1));
    assert!(sessions.get(path).is_some());
    let request = flow.request_delete().unwrap();
    assert_eq!(db.alive(), 0);
    assert_eq!(flow.database(), None);
    let result = request.run(&Cancel::new());
    flow.apply_delete_result(result).unwrap();
    assert_eq!(db.delete_calls(), 1);
    assert!(sessions.get(path).is_none());
    let cancel = Cancel::new();
    cancel.cancel();
    let (mut flow2, db2, _) = setup(vec![(standard("p2", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut flow2, "/tmp/delete2.duckdb", 1).unwrap();
    let req = flow2.request_delete().unwrap();
    let res = req.run(&cancel);
    assert_eq!(
        flow2.apply_delete_result(res),
        Err(SolvePuzzlesError::Cancelled)
    );
    assert_eq!(db2.delete_calls(), 0);
}

#[test]
fn encode_session_is_compact_and_handles_fifty_thousand_results() {
    let results: BTreeMap<PuzzleId, PuzzleOutcome> = (0..50_000_u32)
        .map(|index| {
            (
                PuzzleId::new(format!("p{index:05}")),
                match index % 3 {
                    0 => PuzzleOutcome::Solved,
                    1 => PuzzleOutcome::SolvedWithHelp,
                    _ => PuzzleOutcome::Failed,
                },
            )
        })
        .collect();
    let session = PuzzleSession::with_results(PuzzleFilter::default(), 11, results);
    let bytes = encode_session(&session).unwrap();
    assert!(bytes.len() < 2_500_000);
    assert_eq!(bytes.iter().filter(|byte| **byte == b'\n').count(), 1);
    assert!(!bytes.windows(2).any(|pair| pair == b": "));
    let parsed = store_session::parse_session(&bytes);
    match parsed {
        store_session::ParsedSession::Valid(restored) => {
            assert_eq!(restored.results().len(), 50_000);
            assert_eq!(restored.excluded().len(), 50_000);
        }
        _ => panic!("encoded session did not parse"),
    }
}

#[test]
fn result_application_and_writer_edge_paths_are_covered() {
    use super::super::request_next::NextPuzzleOutcome;

    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let manual = NextPuzzleResult {
        job: flow.next_job,
        database_epoch: flow.database_epoch,
        filter_epoch: flow.filter_epoch,
        outcome: Ok(NextPuzzleOutcome::Ended {
            reason: EndReason::AllShown,
            cursor: 0,
            filter: PuzzleFilter::default(),
            skipped: 0,
        }),
    };
    assert_eq!(
        flow.apply_next_result(manual, Duration::ZERO),
        Err(SolvePuzzlesError::NoDatabase)
    );
    assert!(
        flow.take_session_write_request(Duration::ZERO)
            .unwrap()
            .is_none()
    );
    assert!(flow.take_flush_request().unwrap().is_none());
    assert!(!flow.is_session_pending());
    assert_eq!(flow.session_save_deadline(), None);

    let db = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db.clone(), sessions);
    open_flow(&mut flow, "/tmp/edges.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(1)).unwrap();
    let request = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(request.revision(), 1);
    let result = request.run();
    assert_eq!(result.revision(), 1);
    assert!(flow.take_session_write_result(result).unwrap());
    assert!(flow.take_flush_request().unwrap().is_none());
    // A delete error is returned when its result is current.
    db.set_delete_error(Some(SolvePuzzlesError::ReadOnlyFolder(PathBuf::from(
        "/tmp/edges.duckdb",
    ))));
    let delete = flow.request_delete().unwrap();
    let result = delete.run(&Cancel::new());
    assert_eq!(
        flow.apply_delete_result(result),
        Err(SolvePuzzlesError::ReadOnlyFolder(PathBuf::from(
            "/tmp/edges.duckdb"
        )))
    );

    // Stale delete results are ignored.
    let (mut stale_flow, db2, _) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut stale_flow, "/tmp/stale-delete.duckdb", 1).unwrap();
    let delete = stale_flow.request_delete().unwrap();
    let later = stale_flow.request_open(Path::new("/tmp/other.duckdb"), 2);
    let old_result = delete.run(&Cancel::new());
    assert_eq!(stale_flow.apply_delete_result(old_result), Ok(()));
    let open_result = later.run(&Cancel::new());
    stale_flow.apply_open_result(open_result).unwrap();
    let _ = db2.delete_calls();

    // Writer defaults and explicit debounce are usable directly.
    let writer = SessionWriter::default();
    assert!(!writer.is_pending());
    let mut custom = SessionWriter::with_debounce(Duration::from_millis(5));
    custom.changed(Some(Duration::from_millis(10)));
    assert_eq!(custom.deadline(), Some(Duration::from_millis(15)));
}

#[test]
fn corrupt_session_shapes_and_mismatched_lines_are_unreadable() {
    let mut results = BTreeMap::new();
    results.insert(PuzzleId::new("p1"), PuzzleOutcome::Solved);
    let base = serde_json::json!({
        "version": 1,
        "seed": 1,
        "cursor": 1,
        "filter": {"range": {"min": 1000, "max": 1500}, "themes": []},
        "results": {},
        "state": {
            "kind": "waiting",
            "puzzle": {
                "id": "p1",
                "fen": START_FEN,
                "moves": "e2e4 e7e5",
                "rating": 1200,
                "rating_deviation": 50,
                "popularity": 80,
                "nb_plays": 100
            },
            "played": ["e2e4", "e7e5"],
            "hint": "none",
            "helped": false
        }
    });
    let even_waiting = serde_json::to_vec(&base).unwrap();
    let mut mismatch = base;
    mismatch["state"]["played"] = serde_json::json!(["d2d4"]);
    let mismatch = serde_json::to_vec(&mismatch).unwrap();
    let bad_filter = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "seed": 1,
        "cursor": 0,
        "filter": {"range": {"min": 2000, "max": 1000}, "themes": []},
        "results": {},
        "state": {"kind": "ended", "reason": "not_started"}
    }))
    .unwrap();
    let missing_version = b"{\"seed\":1}";
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let path = "/tmp/corrupt-more.duckdb";
    for bytes in [even_waiting, mismatch, bad_filter, missing_version.to_vec()] {
        sessions.put(Path::new(path), &bytes);
        flow.close_database();
        open_flow(&mut flow, path, 1).unwrap();
        assert!(matches!(
            flow.notice(),
            Some(SessionNotice::UnreadableFile { .. })
        ));
    }
    let _ = results;
}

#[test]
fn closing_or_switching_databases_hands_out_the_last_pending_write() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let first_path = "/tmp/closed-write.duckdb";
    open_flow(&mut flow, first_path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    assert!(flow.is_session_pending());
    let request = flow
        .take_flush_request()
        .unwrap()
        .expect("write after close");
    let result = request.run();
    assert!(flow.take_session_write_result(result).unwrap());
    let bytes = sessions
        .get(Path::new(first_path))
        .expect("session written");
    match super::super::store_session::parse_session(&bytes) {
        super::super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Waiting(_)));
        }
        _ => panic!("closed session write is not readable"),
    }
    assert!(!flow.is_session_pending());
    assert!(flow.take_flush_request().unwrap().is_none());

    let second_path = "/tmp/switch-write.duckdb";
    let third_path = "/tmp/other-write.duckdb";
    open_flow(&mut flow, second_path, 2).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let open = flow.request_open(Path::new(third_path), 3);
    flow.apply_open_result(open.run(&Cancel::new())).unwrap();
    assert_eq!(flow.database(), Some(Path::new(third_path)));
    let request = flow
        .take_flush_request()
        .unwrap()
        .expect("write after switch");
    request.run();
    let bytes = sessions
        .get(Path::new(second_path))
        .expect("old session written");
    match super::super::store_session::parse_session(&bytes) {
        super::super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Waiting(_)));
        }
        _ => panic!("switched session write is not readable"),
    }
}

#[test]
fn an_older_flush_cannot_overwrite_a_newer_flush() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/write-order.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let older = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .expect("debounced write");
    flow.submit_move("e7e6", Duration::from_millis(1_000))
        .unwrap();
    let newer = flow.take_flush_request().unwrap().expect("flush write");
    let newer_result = newer.run();
    flow.take_session_write_result(newer_result).unwrap();
    let older_result = older.run();
    flow.take_session_write_result(older_result).unwrap();
    let bytes = sessions.get(Path::new(path)).expect("session written");
    match super::super::store_session::parse_session(&bytes) {
        super::super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Failed(_)));
        }
        _ => panic!("ordered session write is not readable"),
    }
    assert_eq!(sessions.write_count(), 1);
}

#[test]
fn an_in_flight_write_cannot_recreate_a_deleted_session() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/deleted-session.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let outstanding = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .expect("debounced write");
    let delete = flow.request_delete().unwrap();
    let delete_result = delete.run(&Cancel::new());
    flow.apply_delete_result(delete_result).unwrap();
    assert!(sessions.get(Path::new(path)).is_none());
    let write_result = outstanding.run();
    flow.take_session_write_result(write_result).unwrap();
    assert!(sessions.get(Path::new(path)).is_none());
}

#[test]
fn stale_delete_results_and_closed_sessions_for_deleted_database_are_removed() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    let path = "/tmp/delete-stale-closed.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    assert!(flow.is_session_pending());
    open_flow(&mut flow, path, 2).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let first_delete = flow.request_delete().unwrap();
    open_flow(&mut flow, path, 3).unwrap();
    let second_delete = flow.request_delete().unwrap();
    let old_result = first_delete.run(&Cancel::new());
    assert_eq!(flow.apply_delete_result(old_result), Ok(()));
    assert_eq!(second_delete.run(&Cancel::new()).job, flow.delete_job);
    flow.close_database();

    let store = MemoryStore::default();
    let settings = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1100),
            max: Rating::new(1600),
        },
        themes: vec!["mate".into()],
        ..PuzzleSettings::default()
    };
    settings.save(&store).unwrap();
    let epoch = flow.filter_epoch;
    let loaded = flow.load_settings(&store);
    assert_eq!(loaded.settings, settings);
    assert_eq!(flow.filter_epoch, epoch.wrapping_add(1));
}

#[test]
fn failed_closed_write_keeps_bytes_pending_and_retries_until_success() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/closed-retry.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    *sessions.fail_write.lock().unwrap() = true;
    let request = flow.take_flush_request().unwrap().expect("first write");
    assert!(flow.is_session_pending());
    assert!(flow.take_flush_request().unwrap().is_none());
    let result = request.run();
    assert!(flow.take_session_write_result(result).is_err());
    assert!(flow.is_session_pending());
    assert_eq!(flow.closed_sessions.len(), 1);
    // The next debounced chance before the retry delay does not spin;
    // exactly at the 300 ms deadline it retries.
    assert!(
        flow.take_session_write_request(Duration::from_millis(299))
            .unwrap()
            .is_none()
    );
    *sessions.fail_write.lock().unwrap() = false;
    let retry = flow
        .take_session_write_request(Duration::from_millis(300))
        .unwrap()
        .expect("retry at backoff deadline");
    let result = retry.run();
    assert!(flow.take_session_write_result(result).unwrap());
    assert!(!flow.is_session_pending());
    assert!(flow.closed_sessions.is_empty());
    assert!(flow.take_flush_request().unwrap().is_none());
}

#[test]
fn hint_steps_schedule_saving_only_for_the_solution() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    open_flow(&mut flow, "/tmp/hint-save.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_millis(400));
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(flow.hint(Duration::from_millis(500)), Ok(HintStep::Piece));
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(flow.hint(Duration::from_millis(600)), Ok(HintStep::Target));
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(
        flow.hint(Duration::from_millis(700)),
        Ok(HintStep::Solution)
    );
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(1000))
    );
}

#[test]
fn reopening_with_an_in_flight_write_keeps_gate_order() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/reopen-gate.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    let old_request = flow.take_flush_request().unwrap().expect("old write");
    let open = flow.request_open(Path::new(path), 2);
    flow.apply_open_result(open.run(&Cancel::new())).unwrap();
    assert_eq!(
        flow.submit_move("e7e6", Duration::from_millis(100)),
        Ok(MoveResult::Wrong)
    );
    let new_request = flow.take_flush_request().unwrap().expect("new write");
    let new_result = new_request.run();
    assert!(flow.take_session_write_result(new_result).unwrap());
    let old_result = old_request.run();
    assert!(flow.take_session_write_result(old_result).unwrap());
    let bytes = sessions.get(Path::new(path)).expect("written session");
    match super::super::store_session::parse_session(&bytes) {
        super::super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Failed(_)));
        }
        _ => panic!("session must be readable"),
    }
}

#[test]
fn acceptance_session_numbers_history_and_reopen_do_not_count_twice() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
        (standard("p3", "c2c4 c7c5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-history.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(2000),
    );
    next_tab(&mut flow, Duration::from_millis(2100));
    flow.apply(
        PuzzleAction::FinishOpponentMove,
        Duration::from_millis(2100),
    );
    flow.apply(
        PuzzleAction::SubmitMove("d7d6".into()),
        Duration::from_millis(5100),
    );
    next_tab(&mut flow, Duration::from_millis(5200));
    flow.apply(
        PuzzleAction::FinishOpponentMove,
        Duration::from_millis(5200),
    );
    flow.apply(
        PuzzleAction::SubmitMove("c7c5".into()),
        Duration::from_millis(6200),
    );
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.progress.solved, 2);
    assert_eq!(snapshot.progress.wrong, 1);
    assert_eq!(snapshot.progress.streak, 1);
    assert_eq!(snapshot.progress.total_time_ms, 6000);
    assert_eq!(snapshot.history.len(), 3);
    assert_eq!(snapshot.history[0].puzzle.id, PuzzleId::new("p3"));
    assert_eq!(snapshot.history[0].outcome, PuzzleOutcome::Solved);
    assert_eq!(snapshot.history[1].puzzle.id, PuzzleId::new("p2"));
    assert_eq!(snapshot.history[1].outcome, PuzzleOutcome::Failed);
    assert_eq!(snapshot.history[2].elapsed_ms, 2000);

    let before = snapshot.progress;
    let effects = flow.apply(PuzzleAction::OpenHistory(1), Duration::from_millis(6300));
    assert!(effects.is_empty());
    let reopened = flow.snapshot();
    assert_eq!(reopened.board.as_ref().unwrap().id, PuzzleId::new("p2"));
    assert_eq!(reopened.progress, before);
    assert_eq!(reopened.history.len(), 3);
    flow.apply(
        PuzzleAction::FinishOpponentMove,
        Duration::from_millis(6400),
    );
    flow.apply(
        PuzzleAction::SubmitMove("d7d5".into()),
        Duration::from_millis(6500),
    );
    let after = flow.snapshot();
    assert_eq!(after.progress, before);
    assert_eq!(after.history.len(), 3);
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );
}

impl PuzzleSession {
    pub(crate) fn with_results(
        filter: PuzzleFilter,
        seed: u64,
        results: BTreeMap<PuzzleId, PuzzleOutcome>,
    ) -> Self {
        let excluded = Arc::new(results.keys().cloned().collect());
        Self {
            state: PuzzleState::Ended(EndReason::NotStarted),
            filter,
            seed,
            cursor: 0,
            results,
            excluded,
            progress: PuzzleProgress::default(),
            history: Vec::new(),
        }
    }
}
