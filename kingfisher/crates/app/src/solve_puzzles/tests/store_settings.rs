//! Settings are checked and kept, and failures are told.

use super::*;

#[test]
fn settings_round_trip_validate_and_use_the_choice_store() {
    let store = MemoryStore::new();
    let loaded = PuzzleSettings::load(&store);
    assert_eq!(loaded.settings, PuzzleSettings::default());
    assert!(!loaded.replaced);
    assert_eq!(loaded.settings.range.min.value(), 1000);
    assert_eq!(loaded.settings.range.max.value(), 1500);

    let custom = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1200),
            max: Rating::new(1700),
        },
        themes: vec!["mate".into(), "endgame".into()],
        progressive: true,
        hide_rating: true,
        auto_next: false,
        last_database: None,
    };
    custom.save(&store).unwrap();
    let loaded = PuzzleSettings::load(&store);
    assert_eq!(loaded.settings, custom);
    assert!(!loaded.replaced);
    assert_eq!(
        store.read(SETTINGS_KEY).as_deref(),
        Some(
            r#"{"range":{"min":1200,"max":1700},"themes":["mate","endgame"],"progressive":true,"hide_rating":true}"#
        )
    );
    store
        .write(
            SETTINGS_KEY,
            r#"{"range":{"min":2000,"max":1000},"themes":[],"progressive":false,"hide_rating":false}"#,
        )
        .unwrap();
    let reloaded = PuzzleSettings::load(&store);
    assert_eq!(reloaded.settings, PuzzleSettings::default());
    assert!(reloaded.replaced);
    let invalid = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1500),
            max: Rating::new(1400),
        },
        ..PuzzleSettings::default()
    };
    assert!(!invalid.is_valid());
    assert!(invalid.save(&store).is_err());

    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let loaded = flow.load_settings(&store);
    assert!(loaded.replaced);
    assert_eq!(flow.settings(), &PuzzleSettings::default());
}

#[test]
fn settings_and_filter_validation_leave_state_unchanged() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec!["mate".into()])];
    let (mut flow, _db, _sessions) = setup(items);
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1300),
        max: Rating::new(1400),
    })
    .with_themes(vec!["mate".into()]);
    flow.apply_filter(filter.clone(), Duration::ZERO).unwrap();
    assert_eq!(flow.settings().filter(), filter);
    assert_eq!(
        flow.request_next().err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    assert!(flow.settings().progressive);
    let invalid = PuzzleSettings {
        themes: vec!["".into()],
        ..PuzzleSettings::default()
    };
    assert_eq!(
        flow.set_settings(invalid, Duration::ZERO),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    assert_eq!(
        flow.apply_filter(
            PuzzleFilter {
                range: RatingRange {
                    min: Rating::new(2000),
                    max: Rating::new(1000),
                },
                themes: Vec::new(),
            },
            Duration::ZERO
        ),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    open_flow(&mut flow, "/tmp/settings.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let changed = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1000),
            max: Rating::new(1500),
        },
        themes: vec!["mate".into()],
        progressive: true,
        hide_rating: true,
        auto_next: false,
        last_database: None,
    };
    flow.set_settings(changed.clone(), Duration::from_millis(1))
        .unwrap();
    assert_eq!(flow.settings(), &changed);
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::FilterChanged))
    );
    assert_eq!(
        flow.session().unwrap().outcome_for(&PuzzleId::new("p1")),
        None
    );
    let mut quiet = changed;
    quiet.hide_rating = false;
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.set_settings(quiet.clone(), Duration::ZERO).unwrap();
    assert_eq!(flow.settings(), &quiet);
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
}

#[test]
fn dismissing_a_save_error_keeps_an_unrelated_action_error_visible() {
    let items = vec![(standard("dismiss", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/dismiss-error.duckdb";
    start_tab(&mut flow, path, Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(5));
    flow.apply(
        PuzzleAction::SubmitMove("not-a-move".into()),
        Duration::from_millis(10),
    );
    assert_eq!(flow.snapshot().error, Some(SolvePuzzlesError::IllegalMove));
    *sessions.fail_write.lock().unwrap() = true;
    let effects = flow.apply(PuzzleAction::Timer, Duration::from_millis(300));
    let write = effects
        .into_iter()
        .find_map(|effect| match effect {
            PuzzleEffect::Write(request) => Some(request),
            _ => None,
        })
        .expect("debounced write");
    let result = write.run();
    let effects = flow.apply(
        PuzzleAction::WriteResult(result),
        Duration::from_millis(300),
    );
    assert!(effects.is_empty());
    let both = flow.snapshot();
    assert!(both.save_error.is_some());
    assert_eq!(both.error, Some(SolvePuzzlesError::IllegalMove));
    assert!(both.can_dismiss_save_error);
    flow.apply(PuzzleAction::DismissSaveError, Duration::from_millis(310));
    let dismissed = flow.snapshot();
    assert!(dismissed.save_error.is_none());
    assert_eq!(dismissed.error, Some(SolvePuzzlesError::IllegalMove));
    flow.apply(PuzzleAction::DismissError, Duration::from_millis(320));
    assert!(flow.snapshot().error.is_none());
}

#[derive(Default)]
struct FlakyStore {
    fail: AtomicBool,
    inner: MemoryStore,
}

impl ChoiceStore for FlakyStore {
    fn read(&self, key: &str) -> Option<String> {
        self.inner.read(key)
    }

    fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(StoreError::ReadOnly);
        }
        self.inner.write(key, json)
    }
}

#[test]
fn settings_save_failures_are_reported_and_cleared_by_a_successful_write() {
    let store = Arc::new(FlakyStore::default());
    let items = vec![(standard("flaky", "e2e4 e7e5", 1200), vec![])];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let first = PuzzleSettings {
        progressive: true,
        ..PuzzleSettings::default()
    };
    store.fail.store(true, Ordering::SeqCst);
    let mut effects = flow.apply(PuzzleAction::SetSettings(first), Duration::ZERO);
    let failed = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected save"),
    };
    assert!(effects.is_empty());
    let result = failed.run();
    assert!(matches!(
        result.outcome,
        Err(SolvePuzzlesError::SettingsStorage(_))
    ));
    let effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(1),
    );
    assert!(effects.is_empty());
    assert!(matches!(
        flow.snapshot().error,
        Some(SolvePuzzlesError::SettingsStorage(_))
    ));
    let mut effects = flow.apply(
        PuzzleAction::SetSettings(PuzzleSettings {
            progressive: true,
            auto_next: true,
            ..PuzzleSettings::default()
        }),
        Duration::from_millis(2),
    );
    let second = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected retry save"),
    };
    let result = second.run();
    assert!(matches!(
        result.outcome,
        Err(SolvePuzzlesError::SettingsStorage(_))
    ));
    let effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(3),
    );
    assert!(effects.is_empty());
    store.fail.store(false, Ordering::SeqCst);
    let mut effects = flow.apply(
        PuzzleAction::SetSettings(PuzzleSettings {
            progressive: true,
            auto_next: true,
            hide_rating: true,
            ..PuzzleSettings::default()
        }),
        Duration::from_millis(4),
    );
    let third = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected successful save"),
    };
    let result = third.run();
    assert!(result.outcome.is_ok());
    let effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(5),
    );
    assert!(effects.is_empty());
    assert!(flow.snapshot().error.is_none());
}

#[test]
fn action_dispatch_covers_no_database_errors_pauses_and_notice_dismissal() {
    let mut empty = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    assert!(matches!(
        empty
            .apply(
                PuzzleAction::SetSettings(PuzzleSettings {
                    range: RatingRange {
                        min: Rating::new(1500),
                        max: Rating::new(1000)
                    },
                    ..PuzzleSettings::default()
                }),
                Duration::ZERO
            )
            .as_slice(),
        []
    ));
    assert!(empty.snapshot().error.is_some());
    empty.apply(PuzzleAction::Pause, Duration::ZERO);
    empty.apply(PuzzleAction::Resume, Duration::ZERO);
    assert!(
        empty
            .apply(PuzzleAction::DeleteDatabase, Duration::ZERO)
            .is_empty()
    );
    assert!(empty.snapshot().error.is_some());
    assert!(
        empty
            .apply(PuzzleAction::Analyse, Duration::ZERO)
            .is_empty()
    );
    assert_eq!(empty.snapshot().error, Some(SolvePuzzlesError::NoPuzzle));
    assert!(empty.apply(PuzzleAction::Hint, Duration::ZERO).is_empty());
    assert!(
        empty
            .apply(PuzzleAction::RevealSolution, Duration::ZERO)
            .is_empty()
    );
    assert!(empty.apply(PuzzleAction::Replay, Duration::ZERO).is_empty());
    assert!(
        empty
            .apply(PuzzleAction::StartOver, Duration::ZERO)
            .is_empty()
    );
    assert!(
        empty
            .apply(PuzzleAction::OpenHistory(0), Duration::ZERO)
            .is_empty()
    );
    let invalid_filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1000),
        max: Rating::new(1500),
    })
    .with_themes(vec!["\0".into()]);
    assert!(
        empty
            .apply(PuzzleAction::SetFilter(invalid_filter), Duration::ZERO)
            .is_empty()
    );
    assert!(empty.snapshot().error.is_some());

    let items = vec![
        (puzzle("bad-line", START_FEN, "e2e4 e7e4", 1200), vec![]),
        (standard("good", "e2e4 e7e5", 1200), vec![]),
    ];
    assert!(empty.apply(PuzzleAction::Close, Duration::ZERO).is_empty());
    let (mut flow, db, _sessions) = setup(items);
    let opening = flow.apply(
        PuzzleAction::OpenDatabase(PathBuf::from("/tmp/no-db.duckdb")),
        Duration::ZERO,
    );
    assert!(!opening.is_empty());
    assert_eq!(flow.snapshot().phase, PuzzleTabPhase::Opening);
    let mut effects = flow.apply(
        PuzzleAction::OpenDatabase(PathBuf::from("/tmp/notice.duckdb")),
        Duration::ZERO,
    );
    let open_request = match effects.pop() {
        Some(PuzzleEffect::Open(request)) => request,
        _ => panic!("expected open request"),
    };
    let open_result = open_request.run(&Cancel::new());
    let mut effects = flow.apply(
        PuzzleAction::OpenResult(Box::new(open_result)),
        Duration::ZERO,
    );
    let next_request = match effects.pop() {
        Some(PuzzleEffect::Next(request)) => request,
        _ => panic!("expected next request"),
    };
    assert!(effects.is_empty());
    let next_result = next_request.run(&Cancel::new());
    let effects = flow.apply(
        PuzzleAction::NextResult(Box::new(next_result)),
        Duration::ZERO,
    );
    assert!(effects.is_empty());
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::DamagedPuzzles { count: 1 })
    );
    assert!(
        flow.apply(PuzzleAction::DismissNotice, Duration::ZERO)
            .is_empty()
    );
    assert!(flow.notice().is_none());

    flow.apply(PuzzleAction::Pause, Duration::from_secs(1));
    flow.apply(PuzzleAction::Pause, Duration::from_secs(2));
    flow.apply(PuzzleAction::Resume, Duration::from_secs(3));
    flow.apply(PuzzleAction::Resume, Duration::from_secs(4));
    assert_eq!(flow.snapshot().elapsed_ms, 2_000);
    flow.apply(PuzzleAction::Pause, Duration::from_secs(4));
    assert_eq!(flow.snapshot().elapsed_ms, 2_000);

    db.set_delete_error(Some(SolvePuzzlesError::DatabaseFailed("no".into())));
    let mut effects = flow.apply(PuzzleAction::DeleteDatabase, Duration::from_millis(10));
    let delete_request = match effects.pop() {
        Some(PuzzleEffect::Delete(request)) => request,
        _ => panic!("expected delete"),
    };
    assert!(effects.is_empty());
    let delete_result = delete_request.run(&Cancel::new());
    let effects = flow.apply(
        PuzzleAction::DeleteResult(delete_result),
        Duration::from_millis(20),
    );
    assert!(effects.is_empty());
    assert!(matches!(
        flow.snapshot().error,
        Some(SolvePuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn settings_saves_return_an_effect_and_keep_only_the_newest_value_in_order() {
    let store = Arc::new(MemoryStore::new());
    let items = vec![(standard("save", "e2e4 e7e5", 1200), vec![])];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let first = PuzzleSettings {
        progressive: true,
        ..PuzzleSettings::default()
    };
    let mut effects = flow.apply(PuzzleAction::SetSettings(first), Duration::ZERO);
    let request = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected one SaveSettings effect"),
    };
    assert!(effects.is_empty());
    assert!(store.read(SETTINGS_KEY).is_none());
    let second = PuzzleSettings {
        progressive: true,
        auto_next: true,
        ..PuzzleSettings::default()
    };
    let effects = flow.apply(
        PuzzleAction::SetSettings(second.clone()),
        Duration::from_millis(1),
    );
    assert!(effects.is_empty());
    let result = request.run();
    let mut effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(2),
    );
    let next = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected the waiting SaveSettings effect"),
    };
    assert_eq!(next.settings, second);
    assert!(effects.is_empty());
    let result = next.run();
    flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(3),
    );
    let stored = store.read(SETTINGS_KEY).unwrap();
    assert!(stored.contains("\"auto_next\":true"));
    let before = flow.settings().clone();
    flow.apply(
        PuzzleAction::SettingsSaveResult(SettingsSaveResult {
            job: 0,
            outcome: Err(SolvePuzzlesError::SettingsStorage("stale".into())),
        }),
        Duration::from_millis(4),
    );
    assert_eq!(flow.settings(), &before);
    assert!(flow.snapshot().error.is_none());
}
