//! Engine processes start, share and end with the analysis.

use super::*;

async fn wait_engine_has_lines(analysis: &Analysis, name: &str) {
    wait_snapshot(analysis, |snapshot| {
        snapshot
            .engine(&id(name))
            .is_some_and(|engine| !engine.lines.lines().is_empty())
    })
    .await;
}

// --- driver tests ---------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn several_engines_stream_and_turning_one_off_ends_its_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_engines(&analysis, &state, &["a", "b"]).await;
    {
        let inner = state.lock();
        assert_eq!(inner.launches.len(), 2);
        assert_eq!(inner.configures.len(), 0);
        assert_eq!(inner.searches.len(), 2);
    }
    state.emit("a", vec![start_line(1, 5, 35)]);
    state.emit("b", vec![start_line(1, 6, -20)]);
    wait_engine_has_lines(&analysis, "a").await;
    wait_engine_has_lines(&analysis, "b").await;
    let snapshot = analysis.snapshot();
    assert_eq!(
        snapshot.engine(&id("a")).unwrap().lines.lines()[0].score,
        Score::Centipawns(35)
    );
    assert_eq!(
        snapshot.engine(&id("b")).unwrap().status,
        EngineStatus::Running
    );
    analysis.set_engine_enabled(&id("a"), false).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Off).await;
    assert!(!analysis.snapshot().engine(&id("a")).unwrap().enabled);
    wait_dropped(&state, "a").await;
    assert!(state.active_names().iter().any(|name| name == "b"));
    assert!(
        !analysis
            .snapshot()
            .engine(&id("b"))
            .unwrap()
            .lines
            .lines()
            .is_empty()
    );
    analysis.set_engine_enabled(&id("b"), false).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engines
            .iter()
            .all(|engine| !engine.enabled && engine.status == EngineStatus::Off)
    })
    .await;
    wait_for(&state, |state| state.active_names().is_empty()).await;
    wait_dropped(&state, "b").await;
}

#[tokio::test(start_paused = true)]
async fn positions_without_legal_moves_never_launch_or_search_an_engine() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], mate_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == mate_position()
            && snapshot.engine(&id("a")).is_some_and(|engine| {
                engine.enabled
                    && matches!(engine.lines, ShownLines::NoLegalMoves { .. })
                    && engine.status == EngineStatus::Finished
            })
    })
    .await;
    advance(300).await;
    assert!(state.lock().launches.is_empty());
    assert!(state.lock().searches.is_empty());
    analysis.navigate(path_at(start_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == start_position()).await;
    advance(100).await;
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    state.emit("a", vec![start_line(1, 5, 10)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().len() == 1)
    })
    .await;
    analysis.navigate(path_at(stalemate_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == stalemate_position()
            && snapshot.engine(&id("a")).is_some_and(|engine| {
                matches!(engine.lines, ShownLines::NoLegalMoves { .. })
                    && engine.lines.lines().is_empty()
            })
    })
    .await;
    wait_for(&state, |state| state.active_names().is_empty()).await;
    advance(300).await;
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn shutdown_resolves_only_after_engine_processes_end() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    let mut stopped = Box::pin(analysis.shutdown());
    assert!(stopped.as_mut().now_or_never().is_none());
    let engine_file = PathBuf::from(engine_path("a"));
    wait_for(&state, |state| {
        state.lock().closes_started.contains(&engine_file)
    })
    .await;
    assert!(stopped.as_mut().now_or_never().is_none());
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&engine_file)).await;
    settle().await;
    assert!(stopped.as_mut().now_or_never().is_some());
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn dropping_analysis_ends_hanging_processes_in_bounded_time() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    let shared = Arc::clone(&analysis.shared);
    let engine_file = PathBuf::from(engine_path("a"));
    drop(analysis);
    settle().await;
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&engine_file)).await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn dropping_during_launch_cancels_the_launch_without_a_process() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_waits_cancel: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 1).await;
    let cancel = state.lock().launch_cancels.last().cloned().unwrap();
    assert!(!cancel.is_cancelled());
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    assert!(cancel.is_cancelled());
    settle().await;
    assert_eq!(state.lock().launches.len(), 1);
    assert!(state.lock().dropped.is_empty());
    assert!(state.lock().closes_started.is_empty());
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn dropping_during_configure_bounds_a_hanging_close() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            configure_hangs: true,
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let settings = SearchSettings {
        options: vec![spin("Threads", 2)],
        ..SearchSettings::default()
    };
    let analysis = analysis_with(
        &state,
        vec![config_with_settings("a", settings)],
        start_position(),
    );
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| state.lock().configures.len() == 1).await;
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    let path = PathBuf::from(engine_path("a"));
    wait_for(&state, |state| state.lock().closes_started.contains(&path)).await;
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&path)).await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn line_updates_are_throttled_to_newest_per_window() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 1, 0)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engine(&id("a")).is_some_and(|engine| {
            engine
                .lines
                .lines()
                .first()
                .is_some_and(|line| line.depth == 1)
        })
    })
    .await;
    for depth in 2..=6 {
        state.emit("a", vec![start_line(1, depth, 0)]);
        settle().await;
        assert_eq!(
            snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
            1
        );
    }
    advance(99).await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        1
    );
    advance(1).await;
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines()[0].depth == 6)
    })
    .await;
    state.emit("a", vec![start_line(1, 7, 0)]);
    settle().await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        6
    );
    advance(100).await;
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines()[0].depth == 7)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn changed_waits_without_a_tokio_runtime_context() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    let waker = futures_util::task::noop_waker();
    let mut context = Context::from_waker(&waker);
    let mut changed = Box::pin(analysis.changed());
    assert!(matches!(changed.as_mut().poll(&mut context), Poll::Pending));
    analysis.navigate(path_at(other_position()));
    let mut ready = false;
    for _ in 0..400 {
        if matches!(changed.as_mut().poll(&mut context), Poll::Ready(())) {
            ready = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(ready);
    let mut next = Box::pin(analysis.changed());
    assert!(matches!(next.as_mut().poll(&mut context), Poll::Pending));
    analysis.navigate(path_at(start_position()));
    let mut second_ready = false;
    for _ in 0..400 {
        if matches!(next.as_mut().poll(&mut context), Poll::Ready(())) {
            second_ready = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(second_ready);
}

#[tokio::test(start_paused = true)]
async fn public_api_rejects_unknown_engines_and_duplicate_ids() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    let unknown = Err(AnalyseError::UnknownEngine(id("missing")));
    assert_eq!(analysis.set_engine_enabled(&id("missing"), true), unknown);
    let duplicate = Analysis::new(
        launcher(&state),
        &Handle::current(),
        path_at(start_position()),
        vec![config("a"), config("a")],
    )
    .err();
    assert_eq!(duplicate, Some(AnalyseError::DuplicateEngine(id("a"))));
}

#[test]
fn actor_control_ignores_stale_cancel_finish_and_begin_calls() {
    let control = super::super::send_commands::ActorControl::new();
    assert!(!control.begin(SearchToken(1), Cancel::new()));
    control.set_desired(SearchToken(1));
    assert!(control.is_desired(SearchToken(1)));
    assert!(!control.begin(SearchToken(2), Cancel::new()));
    let cancel = Cancel::new();
    assert!(control.begin(SearchToken(1), cancel.clone()));
    control.cancel(SearchToken(2));
    control.finish(SearchToken(2));
    assert!(control.is_desired(SearchToken(1)));
    assert!(!cancel.is_cancelled());
    control.cancel(SearchToken(1));
    assert!(!control.is_desired(SearchToken(1)));
    assert!(cancel.is_cancelled());
    control.finish(SearchToken(1));
    control.finish(SearchToken(1));
}

#[tokio::test(start_paused = true)]
async fn options_reach_the_engine_once() {
    let state = Arc::new(FakeState::default());
    let settings = SearchSettings {
        lines: MultiPv::new(1).unwrap(),
        limit: SearchLimit::Infinite,
        options: vec![
            check("OwnBook", true),
            combo("Style", "Solid"),
            text("Path", "/tablebase"),
        ],
    };
    let analysis = analysis_with(
        &state,
        vec![config_with_settings("a", settings.clone())],
        start_position(),
    );
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    let configured = state.lock().configures.iter().any(|(path, options)| {
        has_engine_name(path, "a")
            && options.contains(&OptionValue::Check {
                name: "OwnBook".into(),
                value: true,
            })
            && options.contains(&OptionValue::Combo {
                name: "Style".into(),
                value: "Solid".into(),
            })
            && options.contains(&OptionValue::String {
                name: "Path".into(),
                value: "/tablebase".into(),
            })
    });
    assert!(configured);
    analysis.navigate(path_at(other_position()));
    settle().await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    assert_eq!(state.lock().configures.len(), 1, "the engine keeps them");
}

#[tokio::test(start_paused = true)]
async fn closing_the_tab_during_search_ends_process_and_actor() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    assert_eq!(state.lock().live, 1);
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
    assert_eq!(state.lock().launches.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_same_engine_in_two_tabs_has_two_independent_processes() {
    let first_state = Arc::new(FakeState::default());
    let second_state = Arc::new(FakeState::default());
    let first = analysis_with(&first_state, vec![config("a")], start_position());
    let second = analysis_with(&second_state, vec![config("a")], start_position());
    start_engine(&first, &first_state, "a").await;
    start_engine(&second, &second_state, "a").await;
    assert_eq!(first_state.lock().live, 1);
    assert_eq!(second_state.lock().live, 1);
    first.set_engine_enabled(&id("a"), false).unwrap();
    wait_engine_status(&first, "a", EngineStatus::Off).await;
    wait_dropped(&first_state, "a").await;
    assert_no_live(&first_state);
    assert_eq!(second_state.lock().live, 1);
    assert_eq!(second_state.lock().launches.len(), 1);
    wait_snapshot(&second, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.status == EngineStatus::Running)
    })
    .await;
    let first_shared = Arc::clone(&first.shared);
    let second_shared = Arc::clone(&second.shared);
    drop(first);
    drop(second);
    settle().await;
    wait_no_actors(&first_shared).await;
    wait_no_actors(&second_shared).await;
    assert_no_live(&first_state);
    assert_no_live(&second_state);
}

async fn start_with_settings(state: &Arc<FakeState>, settings: SearchSettings) -> Analysis {
    let analysis = analysis_with(
        state,
        vec![config_with_settings("a", settings)],
        start_position(),
    );
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_request(state, "a", |request| request.position == start_position()).await;
    analysis
}

#[tokio::test(start_paused = true)]
async fn equal_settings_configure_the_session_once_across_ten_positions() {
    let state = Arc::new(FakeState::default());
    let settings = SearchSettings {
        options: vec![spin("Threads", 2)],
        ..SearchSettings::default()
    };
    let analysis = start_with_settings(&state, settings).await;
    wait_for(&state, |state| state.lock().configures.len() == 1).await;
    for index in 0..10 {
        let position = if index % 2 == 0 {
            other_position()
        } else {
            third_position()
        };
        analysis.navigate(path_at(position.clone()));
        wait_snapshot(&analysis, |snapshot| snapshot.position == position).await;
        advance(100).await;
        wait_request(&state, "a", |request| request.position == position).await;
    }
    assert_eq!(state.lock().configures.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().searches.len(), 11);
    close_and_assert_clean(analysis, &state).await;
}
