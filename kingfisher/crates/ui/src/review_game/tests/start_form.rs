use super::*;

#[gpui::test]
async fn start_form_exposes_accessible_controls_and_updates_settings(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(state(true)));
    draw(visual);
    let tree = a11y(visual);
    for expected in [
        "\"label\": \"Game review\"",
        "\"label\": \"Start review\"",
        "\"label\": \"Engine\"",
        "\"label\": \"Stockfish 17\"",
        "\"label\": \"Missing Engine (missing)\"",
        "\"label\": \"Search limit\"",
        "\"label\": \"Time (ms)\"",
        "\"label\": \"Depth\"",
        "\"label\": \"Nodes\"",
        "\"label\": \"Compare with opening book\"",
        "\"label\": \"Only mark mistakes and blunders\"",
        "\"label\": \"Add the better move as a variation\"",
        "\"label\": \"Add evaluations to comments\"",
        "\"label\": \"Replace earlier marks and evaluations\"",
        "\"label\": \"Start review\"",
        "\"label\": \"ms\"",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Start).key, "F12");
    assert_eq!(command(&commands, CommandId::Start).name, "Start review");
    assert!(command(&commands, CommandId::Start).enabled);
    assert!(!tree.contains("New report"), "{tree}");
    assert_eq!(command(&commands, CommandId::Cancel).key, "Escape");
    assert!(!command(&commands, CommandId::Cancel).enabled);
    assert!(!command(&commands, CommandId::Resume).enabled);
    assert!(!command(&commands, CommandId::ApplyEdits).enabled);
    assert!(!command(&commands, CommandId::InstallEngine).enabled);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_some())
    );
    assert!(!tree.contains("Choose an installed engine to start the review."));
    assert_eq!(aria_selected_for_label(visual, "Stockfish 17"), Some(true));
    assert_eq!(
        aria_selected_for_label(visual, "Missing Engine"),
        Some(false)
    );
    fixture.actions.borrow_mut().clear();
    fixture
        .view
        .update(visual, |view, cx| view.update_limit_text("500", cx));
    assert!(fixture.actions.borrow().is_empty());

    click_debug(visual, "review-engine-1");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.engine,
        Some(kingfisher_app::run_engine::EngineId::new("missing"))
    );
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::Start).enabled);
    assert_eq!(aria_selected_for_label(visual, "Stockfish 17"), Some(false));
    assert_eq!(
        aria_selected_for_label(visual, "Missing Engine"),
        Some(true)
    );
    click_debug(visual, "review-engine-0");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.engine,
        Some(kingfisher_app::run_engine::EngineId::new("sf"))
    );

    click_debug(visual, "review-limit-depth");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Depth { plies: 12 }
    );
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, cx| view.limit_input.read(cx).text()),
        "12"
    );
    assert!(a11y(visual).contains("plies"));
    let input = visual
        .debug_bounds("text-input-root")
        .expect("limit input bounds");
    visual.simulate_click(input.center(), Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("0");
    visual.run_until_parked();
    draw(visual);
    assert!(a11y(visual).contains("Enter a positive number."));
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Depth { plies: 12 }
    );
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, cx| view.limit_input.read(cx).text()),
        "12"
    );
    assert!(!a11y(visual).contains("Enter a positive number."));
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("24");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Depth { plies: 24 }
    );

    click_debug(visual, "review-limit-depth");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Depth { plies: 24 }
    );
    click_debug(visual, "review-limit-time");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Time { millis: 500 }
    );
    assert!(a11y(visual).contains("ms"));
    let input = visual
        .debug_bounds("text-input-root")
        .expect("limit input bounds");
    visual.simulate_click(input.center(), Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("250");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Time { millis: 250 }
    );
    click_debug(visual, "review-limit-nodes");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Nodes { nodes: 1_000_000 }
    );
    assert!(a11y(visual).contains("nodes"));
    let input = visual
        .debug_bounds("text-input-root")
        .expect("limit input bounds");
    visual.simulate_click(input.center(), Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("1234");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.limit,
        ReviewLimit::Nodes { nodes: 1234 }
    );

    click_debug(visual, "review-option-0");
    click_debug(visual, "review-option-1");
    click_debug(visual, "review-option-2");
    click_debug(visual, "review-option-3");
    click_debug(visual, "review-option-4");
    let options = fixture.state.borrow().as_ref().unwrap().settings.options;
    assert!(options.only_mark_mistakes);
    assert!(!options.add_better_variation);
    assert!(!options.add_evaluations);
    assert!(options.overwrite_earlier_marks);
    assert!(!options.compare_with_book);
    focus_view(&fixture, visual);
    fixture.actions.borrow_mut().clear();
    visual.simulate_keystrokes("f12");
    visual.run_until_parked();
    assert!(fixture.actions.borrow().contains(&ReviewAction::Start));
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().snapshot.status,
        ReviewStatus::Running
    );
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
}

#[gpui::test]
async fn start_form_without_engine_reports_install_and_missing_state_has_fallback(
    cx: &mut TestAppContext,
) {
    let mut initial = state(true);
    initial.engines.clear();
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("No engine installed"), "{tree}");
    click_debug(visual, "review-button-InstallEngine");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::InstallEngine]
    );

    fixture.view.update(visual, |view, cx| {
        *fixture.state.borrow_mut() = None;
        view.refresh(cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("review-game-missing").is_some());
    assert!(a11y(visual).contains("The game tab with this review is closed."));
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    fixture.view.update(visual, |view, cx| {
        view.update_limit_text("100", cx);
        view.change_limit_kind(crate::review_game::LimitKind::Time, cx);
        view.select_engine(&kingfisher_app::run_engine::EngineId::new("sf"), cx);
        view.toggle_option(0, true, cx);
    });
}

#[gpui::test]
async fn table_commands_and_start_ready_cover_disabled_and_missing_cases(cx: &mut TestAppContext) {
    review_style(cx);
    let none = build_commands(None, false, false, Language::English);
    assert!(none.iter().all(|command| !command.enabled));
    let mut initial = state(true);
    initial.can_start = false;
    let unavailable = build_commands(Some(&initial), false, true, Language::English);
    assert!(!command(&unavailable, CommandId::Start).enabled);
    assert!(command(&unavailable, CommandId::DismissError).enabled);
    initial.can_start = true;
    initial.settings.engine = None;
    assert!(!start_ready(&initial));
    initial.settings.engine = Some(kingfisher_app::run_engine::EngineId::new("missing"));
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(a11y(visual).contains("Choose an installed engine to start the review."));
    let _ = fixture;
}
