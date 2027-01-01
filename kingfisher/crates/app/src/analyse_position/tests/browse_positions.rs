//! Going through a game while engines search.

use super::*;

#[tokio::test(start_paused = true)]
async fn navigation_reuses_the_process_and_only_searches_the_last_position() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 4, 20)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().len() == 1)
    })
    .await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().is_empty())
    })
    .await;
    wait_for(&state, |state| state.lock().cancelled.len() == 1).await;
    {
        let inner = state.lock();
        assert_eq!(inner.cancelled[0].1, start_position());
    }
    advance(40).await;
    analysis.navigate(path_at(third_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == third_position()).await;
    advance(80).await;
    assert_eq!(state.lock().searches.len(), 1);
    advance(20).await;
    wait_for(&state, |state| state.lock().searches.len() == 2).await;
    {
        let inner = state.lock();
        assert_eq!(inner.searches[1].1.position, third_position());
        assert_eq!(inner.launches.len(), 1);
    }
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    state.emit("a", vec![line_in(&third_position(), (1, 5, 25), &["b1b2"])]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engine(&id("a")).is_some_and(|engine| {
            engine.lines.lines().len() == 1 && engine.lines.position() == &third_position()
        })
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn cached_finished_results_show_at_once_and_skip_searching_again() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 5, 30)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().len() == 1)
    })
    .await;
    state.finish("a");
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.status == EngineStatus::Finished)
    })
    .await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    advance(100).await;
    wait_for(&state, |state| {
        state
            .active_request("a")
            .is_some_and(|request| request.position == other_position())
    })
    .await;
    state.finish("a");
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == other_position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.status == EngineStatus::Finished)
    })
    .await;
    analysis.navigate(path_at(start_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == start_position()
            && snapshot.engine(&id("a")).is_some_and(|engine| {
                engine.status == EngineStatus::Finished
                    && engine.lines.lines().len() == 1
                    && engine.lines.lines()[0].depth == 5
            })
    })
    .await;
    let searches = state.lock().searches.len();
    advance(300).await;
    assert_eq!(state.lock().searches.len(), searches);
    assert_eq!(state.lock().launches.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn partial_cache_is_continued_without_shallower_lines() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 5, 30)]);
    wait_engine_depth(&analysis, "a", 5).await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    analysis.navigate(path_at(start_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == start_position()).await;
    wait_engine_depth(&analysis, "a", 5).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == start_position()).await;
    state.emit("a", vec![start_line(1, 3, 10)]);
    settle().await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        5
    );
    state.emit("a", vec![start_line(1, 7, 40)]);
    wait_engine_depth(&analysis, "a", 7).await;
    state.finish("a");
    wait_engine_status(&analysis, "a", EngineStatus::Finished).await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        7
    );
    assert_eq!(state.lock().launches.len(), 1);
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn pick(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next() as usize) % bound
        }
    }
}

fn random_name(rng: &mut Rng) -> &'static str {
    if rng.pick(2) == 0 { "a" } else { "b" }
}

fn random_emit(rng: &mut Rng, state: &FakeState) {
    let names = state.active_names();
    if names.is_empty() {
        return;
    }
    let name = names[rng.pick(names.len())].clone();
    let Some(request) = state.active_request(&name) else {
        return;
    };
    let moves = request.position.legal_moves();
    if moves.is_empty() {
        return;
    }
    let Some(mv) = moves.get(rng.pick(moves.len())).copied() else {
        return;
    };
    let max_rank = request.multipv.get();
    let rank = (rng.next() % u64::from(max_rank) + 1) as u16;
    let depth = (rng.next() % 20 + 1) as u32;
    let cp = (rng.next() % 400) as i32 - 200;
    state.emit(&name, vec![search_line(rank, depth, cp, vec![mv])]);
}

fn random_activity(rng: &mut Rng, state: &FakeState) {
    let names = state.active_names();
    if names.is_empty() {
        return;
    }
    let name = names[rng.pick(names.len())].clone();
    if rng.pick(3) == 0 {
        let error = if rng.pick(2) == 0 {
            EngineError::Silent
        } else {
            EngineError::Crashed {
                stderr: Vec::new(),
                stdout: Vec::new(),
            }
        };
        state.fail(&name, error);
    } else {
        state.finish(&name);
    }
}

async fn random_advance(rng: &mut Rng) {
    let ms = match rng.pick(4) {
        0 => 0,
        1 => 50,
        2 => 100,
        _ => 200,
    };
    if ms == 0 {
        settle().await;
    } else {
        advance(ms).await;
    }
}

async fn random_action(rng: &mut Rng, analysis: &Analysis, state: &FakeState, positions: &[Chess]) {
    match rng.pick(6) {
        0 => {
            let position = positions[rng.pick(positions.len())].clone();
            analysis.navigate(path_at(position));
        }
        1 => {
            let name = random_name(rng);
            drop(analysis.set_engine_enabled(&id(name), rng.pick(2) == 0));
        }
        2 => random_emit(rng, state),
        3 => random_activity(rng, state),
        4 => random_advance(rng).await,
        _ => settle().await,
    }
}

fn assert_legal_pv(position: &Chess, line: &SearchLine) {
    let mut current = position.clone();
    for mv in &line.pv {
        current = current.play(*mv).unwrap();
    }
}

fn assert_ready_lines(
    engine: &super::super::EngineAnalysis,
    lines: &[SearchLine],
    position: &Chess,
) {
    assert!(!lines.is_empty());
    let mut previous = 0;
    for line in lines {
        assert!(line.multipv.get() > previous);
        previous = line.multipv.get();
        assert!(line.multipv.get() <= engine.settings.lines.get());
        assert_legal_pv(position, line);
    }
}

fn assert_engine_inactive_is_off(engine: &super::super::EngineAnalysis) {
    if !engine.enabled {
        assert_eq!(engine.status, EngineStatus::Off);
    }
}

fn assert_lines_invariant(snapshot: &AnalysisSnapshot, engine: &super::super::EngineAnalysis) {
    match &engine.lines {
        ShownLines::NoLegalMoves { position } => {
            assert_eq!(position, &snapshot.position);
            assert!(position.legal_moves().is_empty());
        }
        ShownLines::Ready { position, lines } => {
            assert_eq!(position, &snapshot.position);
            assert_ready_lines(engine, lines, position);
        }
        ShownLines::Waiting { position } => {
            assert_eq!(position, &snapshot.position);
            assert!(!position.legal_moves().is_empty());
        }
        ShownLines::Empty { position } => assert_eq!(position, &snapshot.position),
    }
}

fn assert_engine_invariant(snapshot: &AnalysisSnapshot, engine: &super::super::EngineAnalysis) {
    assert_eq!(engine.lines.position(), &snapshot.position);
    assert_engine_inactive_is_off(engine);
    assert_lines_invariant(snapshot, engine);
}

fn assert_snapshot_invariant(snapshot: &AnalysisSnapshot) {
    for engine in &snapshot.engines {
        assert_engine_invariant(snapshot, engine);
    }
}

#[tokio::test(start_paused = true)]
async fn random_interleavings_keep_lines_legal_in_the_shown_position() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    let positions = vec![
        start_position(),
        other_position(),
        third_position(),
        mate_position(),
        stalemate_position(),
    ];
    let mut rng = Rng(0x1234_5678_9abc_def0);
    for _ in 0..120 {
        random_action(&mut rng, &analysis, &state, &positions).await;
        settle().await;
        assert_snapshot_invariant(&analysis.snapshot());
    }
    drop(analysis);
    advance(2000).await;
    wait_for(&state, |state| state.active_names().is_empty()).await;
    wait_for(&state, |state| {
        let inner = state.lock();
        inner.dropped.len() == inner.launches.len()
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn engine_request_carries_the_game_moves_and_cache_distinguishes_history() {
    let state = Arc::new(FakeState::default());
    let start = start_position();
    let direct = path_with(&start, &["e2e4", "e7e5", "g1f3"]);
    let looped = path_with(
        &start,
        &["e2e4", "e7e5", "g1f3", "g8f6", "f3g1", "f6g8", "g1f3"],
    );
    let reordered = path_with(
        &start,
        &["g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "g1f3"],
    );
    let analysis = analysis_with_path(&state, vec![config("a")], direct.clone());
    start_engine(&analysis, &state, "a").await;
    {
        let request = state.active_request("a").unwrap();
        assert_eq!(request.position, start);
        assert_eq!(request.moves, direct.moves());
    }
    finish_with_line(&analysis, &state, &direct, (5, 20, "b8c6")).await;
    assert_eq!(looped.position(), direct.position());
    assert_eq!(reordered.position(), direct.position());
    analysis.navigate(looped.clone());
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == *direct.position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.lines.lines().is_empty())
    })
    .await;
    advance(100).await;
    wait_request(&state, "a", |request| request.moves == looped.moves()).await;
    finish_with_line(&analysis, &state, &looped, (6, 10, "b8c6")).await;
    let searches = state.lock().searches.len();
    analysis.navigate(reordered.clone());
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engine(&id("a")).is_some_and(|engine| {
            engine
                .lines
                .lines()
                .first()
                .is_some_and(|line| line.depth == 5)
        })
    })
    .await;
    advance(200).await;
    assert_eq!(state.lock().searches.len(), searches);
    assert_eq!(state.lock().launches.len(), 1);
}

async fn finish_with_line(
    analysis: &Analysis,
    state: &FakeState,
    path: &PositionPath,
    line: (u32, i32, &str),
) {
    let (depth, cp, token) = line;
    state.emit(
        "a",
        vec![line_in(path.position(), (1, depth, cp), &[token])],
    );
    wait_engine_depth(analysis, "a", depth).await;
    state.finish("a");
    wait_engine_status(analysis, "a", EngineStatus::Finished).await;
}

#[tokio::test(start_paused = true)]
async fn five_hundred_position_changes_in_a_second_start_one_search_on_one_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    for index in 0..500_u32 {
        let position = if index % 2 == 0 {
            other_position()
        } else {
            third_position()
        };
        analysis.navigate(path_at(position.clone()));
        wait_snapshot(&analysis, |snapshot| snapshot.position == position).await;
        advance(2).await;
    }
    assert!(state.active_names().is_empty());
    assert!(state.lock().searches.is_empty());
    advance(100).await;
    wait_for(&state, |state| state.active_names().len() == 1).await;
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

async fn browse_twenty_changes(analysis: &Analysis) -> Chess {
    let mut last = other_position();
    for index in 0..20 {
        last = if index % 2 == 0 {
            other_position()
        } else {
            third_position()
        };
        analysis.navigate(path_at(last.clone()));
        wait_snapshot(analysis, |snapshot| snapshot.position == last).await;
        advance(200).await;
    }
    last
}

#[tokio::test(start_paused = true)]
async fn slow_start_and_configure_survive_fast_browsing() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_delay: Duration::from_secs(5),
            configure_delay: Duration::from_secs(5),
            description_options: vec![EngineOption::Spin {
                name: "Threads".into(),
                default: 1,
                min: 1,
                max: 64,
            }],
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
    let last = browse_twenty_changes(&analysis).await;
    assert_eq!(state.lock().launches.len(), 1);
    assert!(state.lock().searches.is_empty());
    assert!(state.lock().configures.is_empty());
    advance(1000).await;
    advance(5000).await;
    wait_request(&state, "a", |request| request.position == last).await;
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().configures.len(), 1);
    close_and_assert_clean(analysis, &state).await;
}
