use super::*;

#[gpui::test]
async fn chart_supports_hover_click_drag_keyboard_and_one_tab_stop(cx: &mut TestAppContext) {
    let snapshot = small_report();
    let (nodes, sans, selected) = {
        let report = snapshot.report.as_ref().expect("report");
        assert!(report.moves.len() >= 4);
        (
            report
                .moves
                .iter()
                .map(|item| item.node)
                .collect::<Vec<_>>(),
            report
                .moves
                .iter()
                .map(|item| item.san.clone())
                .collect::<Vec<_>>(),
            report.moves[1].node,
        )
    };
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: selected,
        game_revision: Revision::from(0),
        has_moves: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("\"role\": \"Slider\""), "{tree}");
    assert!(tree.contains(&format!("1... {}", sans[1])), "{tree}");
    let hover = chart_point(visual, 2, nodes.len());
    visual.simulate_mouse_move(hover, None, Modifiers::none());
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains(&format!("Move 2. {}", sans[2])),
        "hover readout missing: {tree}"
    );
    visual.simulate_mouse_move(hover, None, Modifiers::none());
    visual.simulate_mouse_up(hover, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.on_chart_mouse_move(
                &MouseMoveEvent {
                    position: point(px(-20.0), px(-20.0)),
                    pressed_button: None,
                    modifiers: Modifiers::none(),
                },
                window,
                cx,
            );
        });
    });

    fixture.events.borrow_mut().clear();
    visual.simulate_click(hover, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(nodes[2])]
    );

    fixture.events.borrow_mut().clear();
    let start = chart_point(visual, 0, nodes.len());
    let end = chart_point(visual, 3, nodes.len());
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(
        fixture.view.read_with(visual, |view, _| (
            view.chart_dragging,
            view.chart_drag_index
        )),
        (false, None)
    );
    assert!(
        fixture
            .events
            .borrow()
            .contains(&ReviewGameEvent::ShowNode(nodes[0]))
    );
    assert!(
        fixture
            .events
            .borrow()
            .contains(&ReviewGameEvent::ShowNode(nodes[3]))
    );

    for _ in 0..8 {
        visual.update(|window, cx| window.focus_next(cx));
        if focused_element(visual).contains("review-chart") {
            break;
        }
    }
    assert!(focused_element(visual).contains("review-chart"));
    fixture.events.borrow_mut().clear();
    visual.simulate_keystrokes("right");
    visual.simulate_keystrokes("left");
    visual.simulate_keystrokes("end");
    visual.simulate_keystrokes("home");
    visual.simulate_keystrokes("a");
    visual.simulate_keystrokes("shift-right");
    visual.run_until_parked();
    let events = fixture.events.borrow().clone();
    assert!(events.contains(&ReviewGameEvent::ShowNode(nodes[2])));
    assert!(events.contains(&ReviewGameEvent::ShowNode(nodes[0])));
    assert!(events.contains(&ReviewGameEvent::ShowNode(*nodes.last().unwrap())));
    assert_eq!(events.len(), 4);
    let mut at_start = fixture.state.borrow().clone().expect("state");
    at_start.selected_node = nodes[0];
    *fixture.state.borrow_mut() = Some(at_start);
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    fixture.events.borrow_mut().clear();
    visual.simulate_keystrokes("left");
    visual.run_until_parked();
    assert!(fixture.events.borrow().is_empty());
    let mut at_end = fixture.state.borrow().clone().expect("state");
    at_end.selected_node = *nodes.last().expect("last node");
    *fixture.state.borrow_mut() = Some(at_end);
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    fixture.events.borrow_mut().clear();
    visual.simulate_keystrokes("right");
    visual.run_until_parked();
    assert!(fixture.events.borrow().is_empty());
    visual.update(|window, cx| window.focus_next(cx));
    assert!(focused_element(visual).contains("review-mistakes-list-box"));
}

/// Shows `node` as the selected one, like the window does after `ShowNode`.
fn select(fixture: &Fixture, node: NodeId, visual: &mut VisualTestContext) {
    if let Some(state) = fixture.state.borrow_mut().as_mut() {
        state.selected_node = node;
    }
    fixture.view.update(visual, |view, cx| view.refresh(cx));
}

#[gpui::test]
async fn the_keys_of_the_mistake_list_choose_and_reveal_far_mistakes(cx: &mut TestAppContext) {
    let mut initial = state(false);
    initial.snapshot = long_report(60);
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let nodes = fixture.view.read_with(visual, |view, _| {
        let report = view
            .state
            .as_ref()
            .and_then(|state| state.snapshot.report.as_ref());
        let moves = &report.expect("report").moves;
        let node = |index: &usize| moves[*index].node;
        view.mistakes.iter().map(node).collect::<Vec<_>>()
    });
    let last = nodes.len() - 1;
    assert!(last > 12);
    let focus = fixture
        .view
        .read_with(visual, |view, _| view.mistakes_focus.clone());
    visual.update(|window, cx| window.focus(&focus, cx));
    for (key, row) in [
        ("down", 0),
        ("down", 1),
        ("pagedown", 11),
        ("up", 10),
        ("end", last),
        ("pageup", last - 10),
        ("home", 0),
    ] {
        fixture.events.borrow_mut().clear();
        visual.simulate_keystrokes(key);
        assert_eq!(
            fixture.events.borrow().as_slice(),
            &[ReviewGameEvent::ShowNode(nodes[row])],
            "{key}"
        );
        select(&fixture, nodes[row], visual);
        draw(visual);
        let id: &'static str = format!("review-mistake-{row}").leak();
        let drawn = visual.debug_bounds(id).expect("the chosen row is drawn");
        let area = visual
            .debug_bounds("review-mistakes-list-box")
            .expect("list");
        assert!(
            drawn.top() >= area.top() && drawn.bottom() <= area.bottom(),
            "{key}"
        );
    }
    fixture.events.borrow_mut().clear();
    visual.simulate_keystrokes("shift-down");
    visual.simulate_keystrokes("x");
    assert!(fixture.events.borrow().is_empty());
}

#[gpui::test]
async fn chart_ignores_clicks_and_keys_when_state_or_chart_is_missing(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None);
    draw(visual);
    assert!(visual.debug_bounds("review-game-missing").is_some());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.on_chart_mouse_down(
                &MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(10.0), px(10.0)),
                    modifiers: Modifiers::none(),
                    click_count: 1,
                    first_mouse: false,
                },
                window,
                cx,
            );
            view.on_chart_mouse_up(&MouseUpEvent::default(), window, cx);
            view.on_chart_key(&key_event("right"), window, cx);
        });
    });
    assert!(fixture.events.borrow().is_empty());
}

#[gpui::test]
async fn chart_pointer_mapping_uses_origin_size_and_clamping(cx: &mut TestAppContext) {
    let initial = state(false);
    let count = initial
        .snapshot
        .report
        .as_ref()
        .map_or(0, |report| report.moves.len());
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let bounds = fixture
        .view
        .read_with(visual, |view, _| *view.chart_bounds.borrow())
        .expect("chart bounds");
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let geometry = ChartGeometry::new(width);
    let at = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
    let results = fixture.view.read_with(visual, |view, _| {
        vec![
            view.chart_index_at(at(-1.0, 0.0), false),
            view.chart_index_at(at(0.0, 0.0), false),
            view.chart_index_at(at(width, height), false),
            view.chart_index_at(at(width + 1.0, 0.0), false),
            view.chart_index_at(at(0.0, height + 1.0), false),
            view.chart_index_at(at(-100.0, -100.0), true),
            view.chart_index_at(at(width + 100.0, height + 100.0), true),
            view.chart_index_at(at(geometry.left + geometry.plot_w * 0.5, 0.0), false),
        ]
    });
    assert_eq!(
        results,
        vec![
            None,
            geometry.nearest_index(0.0, count),
            geometry.nearest_index(width, count),
            None,
            None,
            geometry.nearest_index(-100.0, count),
            geometry.nearest_index(width + 100.0, count),
            geometry.nearest_index(geometry.left + geometry.plot_w * 0.5, count),
        ]
    );
}

#[test]
fn chart_next_index_walks_selection_without_leaving_the_moves() {
    assert_eq!(next_chart_index("left", 0, 4), Some(0));
    assert_eq!(next_chart_index("left", 2, 4), Some(1));
    assert_eq!(next_chart_index("right", 0, 4), Some(1));
    assert_eq!(next_chart_index("right", 2, 4), Some(3));
    assert_eq!(next_chart_index("right", 3, 4), None);
    assert_eq!(next_chart_index("home", 3, 4), Some(0));
    assert_eq!(next_chart_index("end", 0, 4), Some(3));
    assert_eq!(next_chart_index("a", 1, 4), None);
    assert_eq!(next_chart_index("right", 0, 0), None);
    assert_eq!(next_chart_index("right", 0, 1), None);
}
