use super::*;

#[gpui::test]
async fn finished_review_shows_ratings_phases_chart_mistakes_and_actions(cx: &mut TestAppContext) {
    let snapshot = small_report();
    let (first_move, counts) = {
        let report = snapshot.report.as_ref().expect("report");
        assert!(!report.moves.is_empty());
        let counts = [
            format!(
                "{} inaccuracies",
                report
                    .rating
                    .quality_count(Color::White, MoveQuality::Dubious)
                    + report
                        .rating
                        .quality_count(Color::Black, MoveQuality::Dubious)
            ),
            format!(
                "{} mistakes",
                report
                    .rating
                    .quality_count(Color::White, MoveQuality::Mistake)
                    + report
                        .rating
                        .quality_count(Color::Black, MoveQuality::Mistake)
            ),
            format!(
                "{} blunders",
                report
                    .rating
                    .quality_count(Color::White, MoveQuality::Blunder)
                    + report
                        .rating
                        .quality_count(Color::Black, MoveQuality::Blunder)
            ),
        ];
        (report.moves[0].node, counts)
    };
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: first_move,
        game_revision: Revision::from(0),
        has_moves: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-result").is_some());
    assert!(visual.debug_bounds("review-rating-white").is_some());
    assert!(visual.debug_bounds("review-rating-black").is_some());
    assert!(visual.debug_bounds("review-chart").is_some());
    assert!(visual.debug_bounds("review-mistakes-list-box").is_some());
    assert!(visual.debug_bounds("review-mistake-0").is_some());
    let tree = a11y(visual);
    for expected in [
        "Review result",
        "Player ratings",
        "Game phases",
        "Opening book ended at move",
        "Evaluation chart",
        "Mistakes",
        "Blunder",
        "better:",
        "White",
        "Black",
        "accuracy",
        "average loss",
        "New report",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let per_player = [
        format!(
            "{} inaccuracies",
            small_report()
                .report
                .as_ref()
                .unwrap()
                .rating
                .quality_count(Color::White, MoveQuality::Dubious)
        ),
        format!(
            "{} mistakes",
            small_report()
                .report
                .as_ref()
                .unwrap()
                .rating
                .quality_count(Color::Black, MoveQuality::Mistake)
        ),
    ];
    for expected in per_player {
        assert!(tree.contains(&expected), "missing {expected} in {tree}");
    }
    let _ = counts;
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::ApplyEdits).enabled);
    assert!(command(&commands, CommandId::Start).enabled);
    assert_eq!(command(&commands, CommandId::NewReport).name, "New report");

    fixture.events.borrow_mut().clear();
    click_debug(visual, "review-mistake-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(first_move)]
    );
    click_debug(visual, "review-button-ApplyEdits");
    assert_eq!(
        fixture.actions.borrow().last(),
        Some(&ReviewAction::ApplyReport)
    );
    draw(visual);
    assert!(visual.debug_bounds("review-result-applied").is_some());
    assert!(a11y(visual).contains("Report applied."));
    let can_apply = |visual: &mut VisualTestContext| {
        let commands = fixture
            .view
            .read_with(visual, |view, _| view.commands(Language::English));
        command(&commands, CommandId::ApplyEdits).enabled
    };
    assert!(!can_apply(visual));
    for (revision, outdated) in [(2, true), (0, false)] {
        if let Some(state) = fixture.state.borrow_mut().as_mut() {
            state.game_revision = Revision::from(revision);
        }
        fixture.view.update(visual, |view, cx| view.refresh(cx));
        draw(visual);
        assert!(visual.debug_bounds("review-result-applied").is_none());
        assert_eq!(
            visual.debug_bounds("review-result-outdated").is_some(),
            outdated
        );
        assert_eq!(can_apply(visual), !outdated);
    }
}

#[gpui::test]
async fn a_new_report_starts_from_the_form_and_the_old_one_stays_until_then(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, Some(state(false)));
    click_debug(visual, "review-button-NewReport");
    draw(visual);
    assert!(visual.debug_bounds("review-form").is_some());
    assert!(visual.debug_bounds("review-result").is_none());
    click_debug(visual, "review-button-BackToReport");
    draw(visual);
    assert!(visual.debug_bounds("review-result").is_some());
    click_debug(visual, "review-button-NewReport");
    focus_view(&fixture, visual);
    visual.simulate_keystrokes("ctrl-escape");
    draw(visual);
    assert!(visual.debug_bounds("review-form").is_some());
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("review-result").is_some());
    click_debug(visual, "review-button-NewReport");
    click_debug(visual, "review-button-Start");
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
    click_debug(visual, "review-button-Cancel");
    draw(visual);
    assert!(visual.debug_bounds("review-stopped").is_some());
    assert!(visual.debug_bounds("review-form").is_none());
}

#[gpui::test]
async fn long_review_chart_shows_whole_game_and_mistake_list_only_builds_visible_rows(
    cx: &mut TestAppContext,
) {
    let mut snapshot = long_report(300);
    if let Some(report) = snapshot.report.as_mut() {
        report.chart.phases = GamePhases {
            middlegame_ply: Some(1),
            endgame_ply: Some(2),
        };
    }
    let (first_node, last_node, mistakes) = {
        let report = snapshot.report.as_ref().expect("report");
        assert_eq!(report.moves.len(), 300);
        let mistakes = report
            .moves
            .iter()
            .filter(|report| {
                matches!(
                    report.quality,
                    Some(MoveQuality::Dubious | MoveQuality::Mistake | MoveQuality::Blunder)
                )
            })
            .count();
        (report.moves[0].node, report.moves[299].node, mistakes)
    };
    assert!(mistakes > 100, "only {mistakes} mistakes");
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: first_node,
        game_revision: Revision::from(0),
        has_moves: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let chart = visual.debug_bounds("review-chart").expect("chart bounds");
    assert!(f32::from(chart.size.width) < 1_900.0);
    assert!(visual.debug_bounds("review-chart-scroll").is_none());
    assert!(visual.debug_bounds("review-mistake-0").is_some());
    assert!(visual.debug_bounds("review-mistake-100").is_none());
    let list_box = visual
        .debug_bounds("review-mistakes-list-box")
        .expect("mistake list box");
    assert!(
        (f32::from(list_box.size.height) - 4.0 * 64.0).abs() < 0.1,
        "unexpected mistake list height {:?}",
        list_box.size.height
    );
    let tree = a11y(visual);
    assert!(!tree.contains("review-mistake-100"), "{tree}");
    fixture.events.borrow_mut().clear();
    let last = chart_point(visual, 299, 300);
    visual.simulate_click(last, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(last_node)]
    );
}

#[gpui::test]
async fn missing_and_empty_reports_render_safe_fallbacks(cx: &mut TestAppContext) {
    let mut initial = state(false);
    initial.settings.options.compare_with_book = true;
    initial.snapshot.report = None;
    let (fixture, visual) = open(cx, Some(initial.clone()));
    draw(visual);
    assert!(visual.debug_bounds("review-result-missing").is_some());
    assert!(a11y(visual).contains("No review result is available."));

    let snapshot = review_snapshot("*", |_| 0);
    initial.snapshot = snapshot;
    fixture.view.update(visual, |view, cx| {
        *fixture.state.borrow_mut() = Some(initial);
        view.refresh(cx);
    });
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("No moves to show."), "{tree}");
    assert!(tree.contains("No phases to show."), "{tree}");
    assert!(tree.contains("No mistakes or blunders found."), "{tree}");
    assert!(
        tree.contains("The game stayed inside the opening book."),
        "{tree}"
    );
    assert!(tree.contains("This game has no moves to review."), "{tree}");
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.on_chart_key(&key_event("right"), window, cx);
        });
    });

    let mut hidden = fixture
        .state
        .borrow()
        .clone()
        .expect("state remains installed");
    hidden.settings.options.compare_with_book = false;
    fixture.view.update(visual, |view, cx| {
        *fixture.state.borrow_mut() = Some(hidden);
        view.refresh(cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("review-opening-hidden").is_some());
    assert!(!a11y(visual).contains("opening book"));
}

#[gpui::test]
async fn inaccuracy_is_listed_and_counted(cx: &mut TestAppContext) {
    let snapshot = inaccuracy_report();
    let (node, inaccuracies) = {
        let report = snapshot.report.as_ref().expect("report");
        assert_eq!(report.moves[0].quality, Some(MoveQuality::Dubious));
        (
            report.moves[0].node,
            report
                .rating
                .quality_count(Color::White, MoveQuality::Dubious),
        )
    };
    assert!(inaccuracies >= 1);
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: node,
        game_revision: Revision::from(0),
        has_moves: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-mistake-0").is_some());
    assert_eq!(aria_selected_for_label(visual, "Inaccuracy"), Some(true));
    let tree = a11y(visual);
    assert!(tree.contains("Inaccuracy"), "{tree}");
    assert!(
        tree.contains(&format!("{inaccuracies} inaccuracies")),
        "{tree}"
    );
    fixture.events.borrow_mut().clear();
    click_debug(visual, "review-mistake-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(node)]
    );
}

#[gpui::test]
async fn mistake_row_defensively_returns_empty_for_stale_or_missing_data(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(state(false)));
    fixture.view.update(visual, |view, cx| {
        let saved = view.state.take().expect("state");
        let mut no_report = saved.clone();
        no_report.snapshot.report = None;
        view.state = Some(no_report);
        drop(view.render_mistake_row(0, cx));
        view.state = Some(saved);
        drop(view.render_mistake_row(999, cx));
        view.mistakes.push(999);
        let stale = view.mistakes.len() - 1;
        drop(view.render_mistake_row(stale, cx));
    });
}

#[gpui::test]
async fn report_with_moves_but_no_mistakes_shows_empty_mistakes_message(cx: &mut TestAppContext) {
    let snapshot = review_snapshot("1. e4 e5 *", |_| 0);
    let report = snapshot.report.as_ref().expect("report");
    assert!(!report.moves.is_empty());
    assert!(
        report
            .moves
            .iter()
            .all(|item| item.quality != Some(MoveQuality::Mistake))
    );
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: NodeId::root(),
        game_revision: Revision::from(0),
        has_moves: true,
    };
    let (_fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(
        a11y(visual).contains("No mistakes or blunders found."),
        "{}",
        a11y(visual)
    );
}
