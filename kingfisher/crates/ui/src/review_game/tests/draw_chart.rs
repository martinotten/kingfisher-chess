use kingfisher_domain::position_score::Wdl;

use super::*;

#[gpui::test]
async fn chart_handles_missing_points_and_no_better_move(cx: &mut TestAppContext) {
    let mut snapshot = small_report();
    let first_move = {
        let report = snapshot.report.as_mut().expect("report");
        report.chart.points[0].y_value = None;
        report.chart.points[1].y_value = Some(f64::NAN);
        for item in &mut report.moves {
            item.best_move = None;
        }
        report.moves[0].node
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
    assert!(visual.debug_bounds("review-chart").is_some());
    assert!(a11y(visual).contains("no better move"));
    fixture.events.borrow_mut().clear();
    let point = chart_point(visual, 2, 4);
    visual.simulate_click(point, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(fixture.events.borrow().len(), 1);
}

#[gpui::test]
async fn chart_paints_single_point_and_phase_markers_without_panicking(cx: &mut TestAppContext) {
    let single = review_snapshot("1. e4 *", |index| if index == 0 { 20 } else { -60 });
    let y_value = single
        .report
        .as_ref()
        .and_then(|report| report.chart.points.first())
        .and_then(|point| point.y_value)
        .expect("single y") as f32;
    let node = single
        .report
        .as_ref()
        .and_then(|report| report.moves.first().map(|item| item.node))
        .expect("single move");
    let initial = ReviewGameState {
        snapshot: single,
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
    let chart = visual.debug_bounds("review-chart").expect("chart bounds");
    let geometry = ChartGeometry::new(f32::from(chart.size.width));
    let center = (
        f32::from(chart.origin.x) + geometry.x_for_index(0, 1),
        f32::from(chart.origin.y) + geometry.y_for_value(y_value),
    );
    let accent = visual.update(|_, cx| {
        gpui::Background::from(
            crate::apply_theme::Theme::current(cx)
                .palette
                .accent_foreground,
        )
    });
    assert_eq!(
        round_quad_background(visual, center, 2.0),
        Some(accent),
        "single point dot missing"
    );
    let _ = fixture;

    let mut phased = small_report();
    if let Some(report) = phased.report.as_mut() {
        report.chart.phases = GamePhases {
            middlegame_ply: Some(1),
            endgame_ply: Some(2),
        };
    }
    let first = phased
        .report
        .as_ref()
        .and_then(|report| report.moves.first().map(|item| item.node))
        .expect("move");
    let initial = ReviewGameState {
        snapshot: phased,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: first,
        game_revision: Revision::from(0),
        has_moves: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-chart").is_some());
    let _ = fixture;
}

#[gpui::test]
async fn chart_paints_mistake_marker_for_mistake_quality(cx: &mut TestAppContext) {
    let snapshot = review_snapshot(
        "1. e4 e5 2. Nf3 Nc6 *",
        |index| {
            if index == 0 { 20 } else { -130 }
        },
    );
    let (node, mistake_index, y_value, count) = {
        let report = snapshot.report.as_ref().expect("report");
        let index = report
            .moves
            .iter()
            .position(|item| item.quality == Some(MoveQuality::Mistake))
            .expect("expected a mistake");
        let y_value = report.chart.points[index].y_value.expect("mistake y") as f32;
        (report.moves[0].node, index, y_value, report.moves.len())
    };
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
    let chart = visual.debug_bounds("review-chart").expect("chart bounds");
    let geometry = ChartGeometry::new(f32::from(chart.size.width));
    let center = (
        f32::from(chart.origin.x) + geometry.x_for_index(mistake_index, count),
        f32::from(chart.origin.y) + geometry.y_for_value(y_value),
    );
    let yellow = visual.update(|_, cx| {
        gpui::Background::from(crate::apply_theme::Theme::current(cx).palette.shape_yellow)
    });
    assert_eq!(
        round_quad_background(visual, center, 2.7),
        Some(yellow),
        "mistake marker missing"
    );
    let _ = fixture;
}

#[test]
fn chart_geometry_handles_empty_single_and_clamped_inputs() {
    let geometry = ChartGeometry::new(300.0);
    assert_eq!(geometry.nearest_index(0.0, 0), None);
    assert_eq!(geometry.nearest_index(f32::NAN, 2), None);
    assert_eq!(geometry.nearest_index(1.0, 1), Some(0));
    assert_eq!(
        geometry.x_for_index(0, 1),
        geometry.left + geometry.plot_w / 2.0
    );
    assert_eq!(
        geometry.nearest_index(geometry.left + geometry.plot_w + 50.0, 4),
        Some(3)
    );
}

#[test]
fn chart_geometry_handles_values_clamping_centres_and_distances() {
    let geometry = ChartGeometry::new(112.0);
    assert_eq!(geometry.left, 6.0);
    assert_eq!(geometry.top, 10.0);
    assert_eq!(geometry.plot_w, 100.0);
    assert_eq!(geometry.plot_h, 92.0);
    assert_eq!(geometry.y_for_value(1.0), 10.0);
    assert_eq!(geometry.y_for_value(0.0), 56.0);
    assert_eq!(geometry.y_for_value(-1.0), 102.0);
    assert_eq!(geometry.x_for_index(0, 1), 56.0);
    assert_eq!(geometry.x_for_index(2, 5), 56.0);
    assert_eq!(geometry.x_for_index(4, 5), 106.0);
    assert_eq!(geometry.nearest_index(6.0, 5), Some(0));
    assert_eq!(geometry.nearest_index(36.0, 5), Some(1));
    assert_eq!(geometry.nearest_index(56.0, 5), Some(2));
    assert_eq!(geometry.nearest_index(106.0, 5), Some(4));
    assert_eq!(geometry.nearest_index(-50.0, 5), Some(0));
    assert_eq!(geometry.nearest_index(150.0, 5), Some(4));
    assert_eq!(geometry.nearest_index(56.0, 0), None);
    assert_eq!(geometry.nearest_index(f32::NAN, 5), None);
    assert_eq!(geometry.nearest_index(1000.0, 1), Some(0));
}

#[test]
fn chart_shapes_cover_runs_gaps_marks_phases_and_lines() {
    let origin = point(px(10.0), px(20.0));
    let p = |x: f32, y: f32| point(px(10.0 + x), px(20.0 + y));
    let scene = ChartScene {
        samples: vec![
            ChartSample {
                y: None,
                quality: Some(MoveQuality::Good),
            },
            ChartSample {
                y: Some(0.5),
                quality: Some(MoveQuality::Mistake),
            },
            ChartSample {
                y: Some(-0.5),
                quality: Some(MoveQuality::Good),
            },
            ChartSample {
                y: None,
                quality: Some(MoveQuality::Good),
            },
            ChartSample {
                y: Some(0.0),
                quality: Some(MoveQuality::Blunder),
            },
            ChartSample {
                y: Some(1.0),
                quality: Some(MoveQuality::Good),
            },
        ],
        phases: vec![3],
        selected: Some(2),
        hover: Some(4),
        chances: None,
    };
    let shapes = chart_shapes(&scene, ChartGeometry::new(112.0), origin);
    assert_eq!(
        shapes,
        vec![
            ChartShape::Dashed {
                points: vec![p(66.0, 10.0), p(66.0, 102.0)],
                ink: ChartInk::Border,
            },
            ChartShape::Fill {
                points: vec![p(26.0, 33.0), p(46.0, 56.0), p(46.0, 56.0), p(26.0, 56.0),],
                ink: ChartInk::AccentFill,
            },
            ChartShape::Stroke {
                points: vec![p(26.0, 33.0), p(46.0, 79.0)],
                width: 1.5,
                ink: ChartInk::Accent,
            },
            ChartShape::Fill {
                points: vec![p(86.0, 56.0), p(106.0, 10.0), p(106.0, 56.0), p(86.0, 56.0),],
                ink: ChartInk::AccentFill,
            },
            ChartShape::Stroke {
                points: vec![p(86.0, 56.0), p(106.0, 10.0)],
                width: 1.5,
                ink: ChartInk::Accent,
            },
            ChartShape::Dot {
                center: p(26.0, 33.0),
                radius: 2.7,
                ink: ChartInk::Yellow,
            },
            ChartShape::Dot {
                center: p(86.0, 56.0),
                radius: 3.5,
                ink: ChartInk::Danger,
            },
            ChartShape::Stroke {
                points: vec![p(6.0, 56.0), p(106.0, 56.0)],
                width: 1.0,
                ink: ChartInk::Border,
            },
            ChartShape::Stroke {
                points: vec![p(86.0, 10.0), p(86.0, 102.0)],
                width: 1.0,
                ink: ChartInk::Hover,
            },
            ChartShape::Stroke {
                points: vec![p(46.0, 10.0), p(46.0, 102.0)],
                width: 2.0,
                ink: ChartInk::Current,
            },
        ]
    );
}

#[test]
fn chart_shapes_handle_single_points_phase_spacing_and_narrow_widths() {
    let origin = point(px(10.0), px(20.0));
    let p = |x: f32, y: f32| point(px(10.0 + x), px(20.0 + y));
    let single = ChartScene {
        samples: vec![
            ChartSample {
                y: None,
                quality: None,
            },
            ChartSample {
                y: Some(0.25),
                quality: Some(MoveQuality::Good),
            },
            ChartSample {
                y: None,
                quality: None,
            },
        ],
        phases: Vec::new(),
        selected: None,
        hover: None,
        chances: None,
    };
    let shapes = chart_shapes(&single, ChartGeometry::new(112.0), origin);
    assert_eq!(
        shapes,
        vec![
            ChartShape::Dot {
                center: p(56.0, 44.5),
                radius: 2.0,
                ink: ChartInk::Accent,
            },
            ChartShape::Stroke {
                points: vec![p(6.0, 56.0), p(106.0, 56.0)],
                width: 1.0,
                ink: ChartInk::Border,
            },
        ]
    );

    let mut dense = single;
    dense.samples = (0..301)
        .map(|_| ChartSample {
            y: None,
            quality: None,
        })
        .collect();
    dense.phases = vec![1, 2];
    let dense_shapes = chart_shapes(&dense, ChartGeometry::new(112.0), origin);
    let dashed: Vec<&ChartShape> = dense_shapes
        .iter()
        .filter(|shape| matches!(shape, ChartShape::Dashed { .. }))
        .collect();
    assert_eq!(dashed.len(), 1);
    let first_x = 16.0 + 100.0 / 300.0;
    match dashed[0] {
        ChartShape::Dashed { points, ink } => {
            assert_eq!(*ink, ChartInk::Border);
            assert!((f32::from(points[0].x) - first_x).abs() < 0.01);
            assert_eq!(f32::from(points[0].y), 30.0);
            assert_eq!(f32::from(points[1].y), 122.0);
        }
        other => panic!("expected dashed, got {other:?}"),
    }

    let narrow = ChartScene {
        samples: vec![ChartSample {
            y: None,
            quality: None,
        }],
        phases: vec![0],
        selected: None,
        hover: None,
        chances: None,
    };
    let narrow_shapes = chart_shapes(&narrow, ChartGeometry::new(60.0), origin);
    assert!(
        narrow_shapes
            .iter()
            .all(|shape| !matches!(shape, ChartShape::Dashed { .. }))
    );
}

#[test]
fn phase_markers_use_exact_width_and_gap_boundaries() {
    let origin = point(px(10.0), px(20.0));
    let mut scene = ChartScene {
        samples: (0..11)
            .map(|_| ChartSample {
                y: None,
                quality: None,
            })
            .collect(),
        phases: vec![0, 1],
        selected: None,
        hover: None,
        chances: None,
    };
    // Geometry width 72 gives plot_w == PHASE_MIN_WIDTH (60).
    let at_min_width = ChartGeometry::new(72.0);
    assert_eq!(at_min_width.plot_w, 60.0);
    let at_min = chart_shapes(&scene, at_min_width, origin);
    assert_eq!(
        at_min
            .iter()
            .filter(|shape| matches!(shape, ChartShape::Dashed { .. }))
            .count(),
        1
    );
    // Geometry width 76 gives a 64 px plot; count 9 puts phase indices 0
    // and 1 exactly PHASE_GAP (8 px) apart.
    let geometry = ChartGeometry::new(76.0);
    assert_eq!(geometry.plot_w, 64.0);
    scene.samples.truncate(9);
    let boundary = chart_shapes(&scene, geometry, origin);
    let dashed: Vec<_> = boundary
        .iter()
        .filter_map(|shape| match shape {
            ChartShape::Dashed { points, .. } => Some(points.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        dashed.len(),
        2,
        "phase markers at exact width and gap boundaries must stay"
    );
    assert_eq!(
        dashed[0],
        vec![point(px(16.0), px(30.0)), point(px(16.0), px(122.0)),]
    );
    assert_eq!(
        dashed[1],
        vec![point(px(24.0), px(30.0)), point(px(24.0), px(122.0)),]
    );

    let narrower = chart_shapes(&scene, ChartGeometry::new(71.9), origin);
    assert!(
        narrower
            .iter()
            .all(|shape| !matches!(shape, ChartShape::Dashed { .. }))
    );

    let mut close_gap = scene;
    close_gap.phases = vec![0, 1];
    let close = chart_shapes(&close_gap, ChartGeometry::new(75.0), origin);
    assert_eq!(
        close
            .iter()
            .filter(|shape| matches!(shape, ChartShape::Dashed { .. }))
            .count(),
        1
    );
}

#[test]
fn chart_scene_filters_phases_hover_and_finds_the_selected_move() {
    let mut snapshot = small_report();
    let report = snapshot.report.as_mut().expect("report");
    report.chart.phases = GamePhases {
        middlegame_ply: Some(1),
        endgame_ply: Some(4),
    };
    report.chart.points[0].y_value = Some(5.0);
    report.chart.points[1].y_value = Some(f64::NAN);
    let selected = report.moves[2].node;
    let last = report.moves[3].node;
    let scene = ChartScene::from_report(report, selected, Some(4));
    assert_eq!(scene.samples[0].y, Some(1.0));
    assert_eq!(scene.samples[1].y, None);
    assert_eq!(scene.len(), 4);
    assert_eq!(scene.phases, vec![1]);
    assert_eq!(scene.selected, Some(2));
    assert_eq!(scene.hover, None);
    let other = ChartScene::from_report(report, last, Some(3));
    assert_eq!(other.selected, Some(3));
    assert_eq!(other.hover, Some(3));
    let empty = review_snapshot("*", |_| 0);
    let empty_report = empty.report.as_ref().expect("empty report");
    let empty_scene = ChartScene::from_report(empty_report, NodeId::root(), Some(0));
    assert_eq!(empty_scene.len(), 0);
    assert_eq!(empty_scene.selected, None);
    assert_eq!(empty_scene.hover, None);
}

#[test]
fn chances_are_stacked_areas_with_gaps_and_a_column_for_a_single_move() {
    let origin = point(px(10.0), px(20.0));
    let p = |x: f32, y: f32| point(px(10.0 + x), px(20.0 + y));
    let chances = |white, draw| Some(Chances { white, draw });
    let scene = ChartScene {
        samples: vec![
            ChartSample {
                y: Some(0.5),
                quality: Some(MoveQuality::Blunder),
            };
            6
        ],
        phases: vec![2],
        selected: None,
        hover: None,
        chances: Some(vec![
            chances(0.5, 0.25),
            chances(0.0, 0.5),
            None,
            None,
            chances(1.0, 0.0),
            None,
        ]),
    };
    let shapes = chart_shapes(&scene, ChartGeometry::new(112.0), origin);
    let fill = |points: Vec<Point<Pixels>>, ink| ChartShape::Fill { points, ink };
    assert_eq!(
        shapes,
        vec![
            fill(
                vec![p(6.0, 56.0), p(26.0, 102.0), p(26.0, 102.0), p(6.0, 102.0)],
                ChartInk::White
            ),
            fill(
                vec![p(6.0, 33.0), p(26.0, 56.0), p(26.0, 102.0), p(6.0, 56.0)],
                ChartInk::Draw
            ),
            fill(
                vec![p(6.0, 10.0), p(26.0, 10.0), p(26.0, 56.0), p(6.0, 33.0)],
                ChartInk::Black
            ),
            fill(
                vec![p(84.0, 10.0), p(88.0, 10.0), p(88.0, 102.0), p(84.0, 102.0)],
                ChartInk::White
            ),
            fill(
                vec![p(84.0, 10.0), p(88.0, 10.0), p(88.0, 10.0), p(84.0, 10.0)],
                ChartInk::Draw
            ),
            fill(
                vec![p(84.0, 10.0), p(88.0, 10.0), p(88.0, 10.0), p(84.0, 10.0)],
                ChartInk::Black
            ),
            ChartShape::Dashed {
                points: vec![p(46.0, 10.0), p(46.0, 102.0)],
                ink: ChartInk::Border,
            },
            ChartShape::Stroke {
                points: vec![p(6.0, 56.0), p(106.0, 56.0)],
                width: 1.0,
                ink: ChartInk::Border,
            },
        ]
    );
}

fn reviewed(snapshot: ReviewSnapshot) -> ReviewGameState {
    let first = snapshot.report.as_ref().expect("report").moves[0].node;
    ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new(EngineId::new("sf"), "Stockfish 17")],
        selected_node: first,
        game_revision: Revision::from(0),
        has_moves: true,
    }
}

#[gpui::test]
async fn the_chart_can_show_how_likely_each_result_is(cx: &mut TestAppContext) {
    let mut snapshot = small_report();
    let report = snapshot.report.as_mut().expect("report");
    report.chart.points[0].wdl = Some(Wdl {
        win: 335,
        draw: 335,
        loss: 330,
    });
    let (_fixture, visual) = open(cx, Some(reviewed(snapshot)));
    let tree = a11y(visual);
    assert!(tree.contains("Move 1. e4, evaluation"), "{tree}");
    let toggle = visual
        .debug_bounds("review-chart-chances")
        .expect("choice of the chart");
    visual.simulate_click(toggle.center(), Modifiers::none());
    visual.run_until_parked();
    let tree = a11y(visual);
    let shown = "Move 1. e4: White 34 %, draw 33 %, Black 33 %";
    assert!(tree.contains(shown), "{tree}");
    // A move without chances still tells its evaluation.
    let second = chart_point(visual, 1, 4);
    visual.simulate_mouse_move(second, None, Modifiers::none());
    visual.run_until_parked();
    assert!(a11y(visual).contains("Move 1... e5, evaluation"));
}

#[gpui::test]
async fn an_engine_without_chances_offers_no_choice(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(reviewed(small_report())));
    draw(visual);
    assert!(visual.debug_bounds("review-chart").is_some());
    assert!(visual.debug_bounds("review-chart-chances").is_none());
}
