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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: selected,
        can_start: true,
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
    assert!(focused_element(visual).contains("review-mistake-0"));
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
