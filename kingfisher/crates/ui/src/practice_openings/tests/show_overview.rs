use super::*;

#[gpui::test]
async fn overview_shows_stats_lists_controls_opens_lines_and_emits_actions(
    cx: &mut TestAppContext,
) {
    let after_d5 = PositionKey::of(&after_moves(&["d4", "d5"]));
    let mut state = overview_with_lists();
    Arc::make_mut(&mut state.gaps).gaps[0].position = after_d5.clone();
    let (fixture, visual) = open(cx, state);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_some())
    );
    draw(visual);
    assert!(visual.debug_bounds("practice-overview").is_some());
    for id in [
        "practice-stat-due",
        "practice-stat-new",
        "practice-stat-learned",
        "practice-stat-total",
        "practice-difficult-list-box",
        "practice-gap-list-box",
        "practice-button-Practice",
    ] {
        assert!(visual.debug_bounds(id).is_some(), "missing {id}");
    }
    let tree = a11y(visual);
    for expected in [
        "\"label\": \"Opening practice\"",
        "\"label\": \"club-repertoire.pgn · White\"",
        "\"label\": \"Due: 3\"",
        "\"label\": \"New: 2\"",
        "\"label\": \"Learned: 7\"",
        "\"label\": \"Total: 12\"",
        "\"label\": \"Colour\"",
        "\"label\": \"Mode\"",
        "\"label\": \"White\"",
        "\"label\": \"Black\"",
        "\"label\": \"Single positions\"",
        "\"label\": \"Whole lines\"",
        "\"label\": \"Start practice\"",
        "\"label\": \"Difficult lines\"",
        "\"label\": \"Gaps\"",
        "1. e4 e5 2. Nf3 — mistakes 2, lapses 1, difficulty 6.5",
        "1. d4 d5 — 1,234 games",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Practice).key.keys, "P");
    assert!(command(&commands, CommandId::Practice).enabled);
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);

    click_debug(visual, "practice-difficult-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PracticeOpeningsEvent::OpenPosition(key())]
    );
    fixture.events.borrow_mut().clear();
    click_debug(visual, "practice-gap-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PracticeOpeningsEvent::OpenPosition(after_d5)]
    );
    click_debug(visual, "practice-color-black");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::SetColor(Color::Black))
    );
    click_debug(visual, "practice-mode-whole");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::SetMode(SessionMode::WholeLines))
    );
    click_debug(visual, "practice-button-Practice");
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
}

#[gpui::test]
async fn overview_empty_lists_disable_start_and_p_key_is_ignored(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, overview_without_lists());
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("No difficult lines yet."), "{tree}");
    assert!(tree.contains("No gaps found."), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::Practice).enabled);
    focus_view(&fixture, visual);
    fixture.actions.borrow_mut().clear();
    visual.simulate_keystrokes("p");
    settle(visual);
    assert!(actions(&fixture).is_empty());

    fixture.gone.set(true);
    refresh(&fixture, visual);
    draw(visual);
    assert!(visual.debug_bounds("practice-missing").is_some());
    assert!(a11y(visual).contains("The practice tab is closed."));
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
}

#[gpui::test]
async fn overview_lists_are_virtualised_and_p_key_emits_start(cx: &mut TestAppContext) {
    let mut state = overview_with_lists();
    let stats = Arc::make_mut(&mut state.stats);
    stats.total = 100;
    stats.difficult_lines = (0..100)
        .map(|index| DifficultLine {
            card: key(),
            line: vec![format!("line-{index}")],
            mistakes: 2,
            lapses: 1,
            difficulty: 5.0,
        })
        .collect();
    Arc::make_mut(&mut state.gaps).gaps = (0..100)
        .map(|index| CoverageGap {
            line: vec![format!("gap-{index}")],
            opponent_move: "e5".to_owned(),
            position: key(),
            games: None,
        })
        .collect();
    let (fixture, visual) = open(cx, state);
    draw(visual);
    assert!(visual.debug_bounds("practice-difficult-0").is_some());
    assert!(visual.debug_bounds("practice-difficult-50").is_none());
    assert!(visual.debug_bounds("practice-gap-0").is_some());
    assert!(visual.debug_bounds("practice-gap-50").is_none());
    // Long lists end where the window ends.
    let view = visual.debug_bounds("practice-overview").expect("overview");
    for id in ["practice-difficult-list-box", "practice-gap-list-box"] {
        let list_box = visual.debug_bounds(id).expect("list box");
        let below = f32::from(view.bottom() - list_box.bottom());
        assert!((0.0..=24.0).contains(&below), "{id}: {below}");
    }
    let tree = a11y(visual);
    assert!(!tree.contains("line-50"), "{tree}");
    assert!(!tree.contains("gap-50"), "{tree}");
    assert!(tree.contains("line-0"), "{tree}");
    assert!(tree.contains("gap-0"), "{tree}");
    focus_view(&fixture, visual);
    fixture.actions.borrow_mut().clear();
    visual.simulate_keystrokes("ctrl-p");
    settle(visual);
    assert!(actions(&fixture).is_empty());
    visual.simulate_keystrokes("p");
    settle(visual);
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
}

#[gpui::test]
async fn narrow_black_overview_grid_shows_empty_lines_and_keeps_lists(cx: &mut TestAppContext) {
    let mut state = overview_with_lists();
    state.color = Color::Black;
    Arc::make_mut(&mut state.stats).difficult_lines[0]
        .line
        .clear();
    Arc::make_mut(&mut state.gaps).gaps[0].line.clear();
    let (fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(600.0), px(700.0)));
    settle(visual);
    draw(visual);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_some())
    );
    let tree = a11y(visual);
    assert!(tree.contains("club-repertoire.pgn · Black"), "{tree}");
    assert!(
        tree.contains("Starting position — mistakes 2, lapses 1, difficulty 6.5"),
        "{tree}"
    );
    assert!(tree.contains("Starting position — 1,234 games"), "{tree}");
}

#[gpui::test]
async fn overview_layouts_follow_exact_width_and_show_selected_controls(cx: &mut TestAppContext) {
    let mut state = overview_with_lists();
    Arc::make_mut(&mut state.stats).difficult_lines = (0..5)
        .map(|index| DifficultLine {
            card: key(),
            line: vec![format!("line-{index}")],
            mistakes: 1,
            lapses: 0,
            difficulty: 5.0,
        })
        .collect();
    Arc::make_mut(&mut state.gaps).gaps = (0..5)
        .map(|index| CoverageGap {
            line: vec![format!("gap-{index}")],
            opponent_move: "e5".to_owned(),
            position: key(),
            games: Some(10),
        })
        .collect();
    let (_fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(700.0), px(800.0)));
    settle(visual);
    draw(visual);
    let due = visual.debug_bounds("practice-stat-due").expect("due");
    let new = visual.debug_bounds("practice-stat-new").expect("new");
    let learned = visual
        .debug_bounds("practice-stat-learned")
        .expect("learned");
    let total = visual.debug_bounds("practice-stat-total").expect("total");
    assert_eq!(due.origin.y, new.origin.y);
    assert_eq!(due.origin.y, learned.origin.y);
    assert_eq!(due.origin.y, total.origin.y);
    let difficult = visual
        .debug_bounds("practice-difficult-section")
        .expect("difficult");
    let gap = visual.debug_bounds("practice-gap-section").expect("gap");
    assert_eq!(difficult.origin.y, gap.origin.y);
    assert!(gap.origin.x > difficult.origin.x);
    let list_box = visual
        .debug_bounds("practice-difficult-list-box")
        .expect("list box");
    // All five rows fit into the window.
    assert!((f32::from(list_box.size.height) - 5.0 * 48.0).abs() < 0.1);
    let gap_box = visual
        .debug_bounds("practice-gap-list-box")
        .expect("gap list box");
    assert_eq!(gap_box.bottom(), list_box.bottom());
    let primary = background_of(visual, "practice-button-Practice");
    assert_eq!(background_of(visual, "practice-color-white"), primary);
    assert_ne!(background_of(visual, "practice-color-black"), primary);
    assert_eq!(background_of(visual, "practice-mode-single"), primary);
    assert_ne!(background_of(visual, "practice-mode-whole"), primary);

    visual.simulate_resize(size(px(699.0), px(800.0)));
    settle(visual);
    draw(visual);
    let due = visual.debug_bounds("practice-stat-due").expect("due");
    let learned = visual
        .debug_bounds("practice-stat-learned")
        .expect("learned");
    assert!(learned.origin.y > due.origin.y);
    let difficult = visual
        .debug_bounds("practice-difficult-section")
        .expect("difficult");
    let gap = visual.debug_bounds("practice-gap-section").expect("gap");
    assert!(gap.origin.y > difficult.origin.y);
    let list_box = visual
        .debug_bounds("practice-difficult-list-box")
        .expect("list box");
    assert!(f32::from(list_box.size.height) >= 3.0 * 48.0);
    let gap_box = visual
        .debug_bounds("practice-gap-list-box")
        .expect("gap list box");
    assert!(f32::from(gap_box.size.height) >= 3.0 * 48.0);
    let view = visual.debug_bounds("practice-overview").expect("overview");
    assert!(gap_box.bottom() <= view.bottom());
}

#[gpui::test]
async fn sync_lists_resets_only_for_count_changes_and_keeps_scroll_otherwise(
    cx: &mut TestAppContext,
) {
    let mut state = overview_with_lists();
    let stats = Arc::make_mut(&mut state.stats);
    stats.total = 100;
    stats.difficult_lines = (0..100)
        .map(|index| DifficultLine {
            card: key(),
            line: vec![format!("line-{index}")],
            mistakes: 2,
            lapses: 1,
            difficulty: 5.0,
        })
        .collect();
    Arc::make_mut(&mut state.gaps).gaps = (0..100)
        .map(|index| CoverageGap {
            line: vec![format!("gap-{index}")],
            opponent_move: "e5".to_owned(),
            position: key(),
            games: None,
        })
        .collect();
    let (fixture, visual) = open(cx, state.clone());
    draw(visual);
    fixture.view.update(visual, |view, _| {
        view.difficult_list.scroll_to(gpui::ListOffset {
            item_ix: 10,
            offset_in_item: px(4.0),
        });
        view.gap_list.scroll_to(gpui::ListOffset {
            item_ix: 12,
            offset_in_item: px(2.0),
        });
    });
    let mut same_count = state.clone();
    Arc::make_mut(&mut same_count.stats).difficult_lines[0].mistakes = 9;
    Arc::make_mut(&mut same_count.gaps).gaps[0].games = Some(5);
    set_state(&fixture, visual, Some(same_count));
    fixture.view.read_with(visual, |view, _| {
        assert_eq!(view.difficult_list.item_count(), 100);
        assert_eq!(view.difficult_list.logical_scroll_top().item_ix, 10);
        assert_eq!(
            view.difficult_list.logical_scroll_top().offset_in_item,
            px(4.0)
        );
        assert_eq!(view.gap_list.item_count(), 100);
        assert_eq!(view.gap_list.logical_scroll_top().item_ix, 12);
        assert_eq!(view.gap_list.logical_scroll_top().offset_in_item, px(2.0));
    });

    let mut changed_count = state;
    Arc::make_mut(&mut changed_count.stats)
        .difficult_lines
        .truncate(50);
    Arc::make_mut(&mut changed_count.gaps).gaps.truncate(40);
    set_state(&fixture, visual, Some(changed_count));
    fixture.view.read_with(visual, |view, _| {
        assert_eq!(view.difficult_list.item_count(), 50);
        assert_eq!(view.difficult_list.logical_scroll_top().item_ix, 0);
        assert_eq!(view.gap_list.item_count(), 40);
        assert_eq!(view.gap_list.logical_scroll_top().item_ix, 0);
    });
}

#[gpui::test]
async fn the_bar_shows_how_many_positions_are_counted(cx: &mut TestAppContext) {
    let mut state = overview_without_lists();
    state.comparison = GameComparison::Running { done: 1, total: 4 };
    let (_fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Counting games: 1 of 4 positions"), "{tree}");
    assert!(tree.contains("\"numeric_value\": 25"), "{tree}");
    assert!(!tree.contains("No gaps found."), "nobody knows yet");
}
