//! A failing engine says why, and the others go on.

use super::*;

#[tokio::test(start_paused = true)]
async fn failed_engine_reports_reason_while_other_continues() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_engines(&analysis, &state, &["a", "b"]).await;
    state.fail(
        "a",
        EngineError::Crashed {
            stderr: vec!["boom".into()],
            stdout: Vec::new(),
        },
    );
    wait_engine_status(
        &analysis,
        "a",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: vec!["boom".into()],
            stdout: Vec::new(),
        }),
    )
    .await;
    wait_dropped(&state, "a").await;
    assert_eq!(state.active_names(), vec!["b".to_string()]);
    let searches = state.lock().searches.len();
    advance(300).await;
    assert_eq!(state.lock().searches.len(), searches);
    assert_eq!(
        state
            .lock()
            .launches
            .iter()
            .filter(|path| has_engine_name(path, "a"))
            .count(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn retrying_failed_engine_starts_a_fresh_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_engines(&analysis, &state, &["a", "b"]).await;
    state.fail("a", EngineError::Silent);
    wait_engine_status(&analysis, "a", EngineStatus::Failed(EngineError::Silent)).await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == other_position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| matches!(engine.status, EngineStatus::Failed(_)))
    })
    .await;
    advance(100).await;
    wait_request(&state, "b", |request| request.position == other_position()).await;
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    assert_eq!(
        state
            .lock()
            .launches
            .iter()
            .filter(|path| has_engine_name(path, "a"))
            .count(),
        2
    );
}

fn hashed_settings(lines: u16, hash: i64) -> SearchSettings {
    SearchSettings {
        lines: MultiPv::new(lines).unwrap(),
        limit: SearchLimit::Depth(12),
        options: vec![spin("Threads", 2), spin("Hash", hash)],
    }
}

async fn enable_rejected_hash(state: &FakeState, analysis: &Analysis) {
    state.set_script(
        "a",
        FakeScript {
            reject_option: Some(("Hash".into(), OptionRejection::OutOfRange)),
            ..FakeScript::default()
        },
    );
    for name in ["a", "b"] {
        analysis.set_engine_enabled(&id(name), true).unwrap();
    }
    settle().await;
    advance(100).await;
    wait_engine_status(
        analysis,
        "a",
        EngineStatus::Failed(EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::OutOfRange,
        }),
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn invalid_option_fails_at_that_engine_and_other_engine_continues() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(
        &state,
        vec![
            config_with_settings("a", hashed_settings(2, 2048)),
            config("b"),
        ],
        start_position(),
    );
    enable_rejected_hash(&state, &analysis).await;
    wait_for(&state, |state| {
        state.active_names() == vec!["b".to_string()]
    })
    .await;
    let inner = state.lock();
    assert_eq!(inner.launches.len(), 2);
    let hash = inner.configures.iter().find(|(path, options)| {
        has_engine_name(path, "a") && options.iter().any(|option| option.name() == "Hash")
    });
    assert!(hash.is_some());
}

#[tokio::test(start_paused = true)]
async fn launch_faults_become_failed_with_their_reason() {
    let state = Arc::new(FakeState::default());
    let faults = [
        ("n", FakeFault::NotFound),
        ("x", FakeFault::NotExecutable),
        ("u", FakeFault::NotAnEngine),
        ("s", FakeFault::Silent),
        ("c", FakeFault::Crashed),
    ];
    for (name, fault) in faults {
        state.set_script(
            name,
            FakeScript {
                launch_fault: Some(fault),
                ..FakeScript::default()
            },
        );
    }
    let configs: Vec<EngineConfig> = faults.iter().map(|(name, _)| config(name)).collect();
    let analysis = analysis_with(&state, configs, start_position());
    for (name, _) in faults {
        analysis.set_engine_enabled(&id(name), true).unwrap();
    }
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engines.iter().all(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    for (name, fault) in faults {
        let error = fault.error(Path::new(&engine_path(name)));
        wait_engine_status(&analysis, name, EngineStatus::Failed(error)).await;
    }
    advance(300).await;
    assert_eq!(state.lock().launches.len(), 5);
}

#[tokio::test(start_paused = true)]
async fn shutdown_resolves_after_an_actor_panics() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "p",
        FakeScript {
            panic_launch: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("p")], start_position());
    analysis.set_engine_enabled(&id("p"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("p"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_engine_status(
        &analysis,
        "p",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: Vec::new(),
            stdout: Vec::new(),
        }),
    )
    .await;
    let mut stopped = Box::pin(analysis.shutdown());
    assert!(stopped.as_mut().now_or_never().is_some());
    assert_eq!(analysis.shared.actor_count(), 0);
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn actor_panic_becomes_failed_crashed() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "p",
        FakeScript {
            panic_launch: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("p")], start_position());
    analysis.set_engine_enabled(&id("p"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("p"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_engine_status(
        &analysis,
        "p",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: Vec::new(),
            stdout: Vec::new(),
        }),
    )
    .await;
    assert_eq!(state.lock().launches.len(), 1);
    let _ = EngineStatus::Failed(FakeFault::NotAnEngine.error(Path::new("x")));
}

#[tokio::test(start_paused = true)]
async fn silent_engine_during_cancel_fails_and_does_not_restart_alone() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            silent_on_cancel: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == other_position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.status == EngineStatus::Failed(EngineError::Silent))
    })
    .await;
    advance(500).await;
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.status == EngineStatus::Starting)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| {
        state
            .active_request("a")
            .is_some_and(|request| request.position == other_position())
    })
    .await;
    assert_eq!(state.lock().launches.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn crashing_at_every_start_never_loops_and_retries_only_when_asked() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_fault: Some(FakeFault::Crashed),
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
    wait_engine_status(
        &analysis,
        "a",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: vec!["err".into()],
            stdout: vec!["out".into()],
        }),
    )
    .await;
    for attempt in 2..=5 {
        analysis.set_engine_enabled(&id("a"), true).unwrap();
        wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
        advance(100).await;
        wait_for(&state, |state| state.lock().launches.len() == attempt).await;
        wait_snapshot(&analysis, |snapshot| {
            snapshot
                .engine(&id("a"))
                .is_some_and(|engine| matches!(engine.status, EngineStatus::Failed(_)))
        })
        .await;
    }
    advance(500).await;
    assert_eq!(state.lock().launches.len(), 5);
    assert!(state.lock().searches.is_empty());
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn engine_removed_from_disk_keeps_running_until_a_retry_fails() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 5, 10)]);
    wait_engine_depth(&analysis, "a", 5).await;
    state.set_script(
        "a",
        FakeScript {
            launch_fault: Some(FakeFault::NotFound),
            ..FakeScript::default()
        },
    );
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().created, 1);
    state.fail("a", EngineError::Silent);
    wait_engine_status(&analysis, "a", EngineStatus::Failed(EngineError::Silent)).await;
    wait_dropped(&state, "a").await;
    let log = write_engine_log(&analysis.engine_log(&id("a")));
    assert_eq!(log, format!("< id name {}\n", engine_path("a")));
    assert_eq!(analysis.engine_log(&id("b")), []);
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 2).await;
    wait_engine_status(
        &analysis,
        "a",
        EngineStatus::Failed(EngineError::NotFound(PathBuf::from(engine_path("a")))),
    )
    .await;
    assert!(state.active_names().is_empty());
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}
