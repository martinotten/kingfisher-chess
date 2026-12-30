#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "review view tests walk complete screens and full error tables"
)]
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Focusable, Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::review_game::{
    GameReport, MoveReport, OpeningExit, PartialReview, PhaseReport, ReviewError, ReviewFailure,
    ReviewLimit, ReviewOptions, ReviewProgress, ReviewSettings, ReviewSnapshot, ReviewStatus,
};
use kingfisher_app::run_engine::{EngineError, OptionRejection};
use kingfisher_domain::edit_tree::{Edit, EditError, Revision};
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, ChartMode, ChartPoint, ChartSeries, GamePhase, GamePhases, GameRating,
    MoveQuality,
};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Position};

use super::build_commands::{CommandId, build_commands};
use super::format_score::{format_accuracy, format_loss, format_score, phase_name};
use super::read_state::{ReviewEngineChoice, ReviewGameState, start_ready};
use super::render_rating::{accuracy_text, loss_text};
use super::translate_errors::{error_problem, failure_problem};
use super::{Command, ReviewAccess, ReviewAction, ReviewGameEvent, ReviewGameView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::{Language, translate};

struct Fixture {
    view: gpui::Entity<ReviewGameView>,
    state: Rc<RefCell<Option<ReviewGameState>>>,
    error: Rc<RefCell<Option<ReviewError>>>,
    actions: Rc<RefCell<Vec<ReviewAction>>>,
    events: Rc<RefCell<Vec<ReviewGameEvent>>>,
}

fn node_ids(pgn: &str) -> Vec<NodeId> {
    parse_game(pgn).tree.main_line().skip(1).collect()
}

fn snapshot_for(report: GameReport) -> ReviewSnapshot {
    let total = report.moves.len();
    let partial = PartialReview {
        rating: report.rating.clone(),
        moves: report.moves.clone(),
    };
    ReviewSnapshot {
        status: ReviewStatus::Finished,
        progress: ReviewProgress {
            completed: total,
            total,
        },
        partial,
        report: Some(report),
    }
}

fn small_report() -> ReviewSnapshot {
    let nodes = node_ids("1. e4 e5 2. Ke2 Nc6 *");
    let specs = [
        ("e4", Some(MoveQuality::Blunder)),
        ("e5", Some(MoveQuality::Good)),
        ("Ke2", Some(MoveQuality::Mistake)),
        ("Nc6", Some(MoveQuality::Good)),
    ];
    let moves: Vec<MoveReport> = nodes
        .iter()
        .zip(specs)
        .enumerate()
        .map(|(index, (&node, (san, quality)))| MoveReport {
            node,
            side: if index % 2 == 0 {
                Color::White
            } else {
                Color::Black
            },
            san: san.to_owned(),
            is_null: false,
            score_before: Some(Score::Centipawns(20)),
            score_after: Some(if quality == Some(MoveQuality::Blunder) {
                Score::Centipawns(-300)
            } else {
                Score::Centipawns(30)
            }),
            best_move: Some("d4".to_owned()),
            quality,
            accuracy: None,
            centipawn_loss: None,
            phase: GamePhase::Opening,
        })
        .collect();
    let points: Vec<ChartPoint> = moves
        .iter()
        .enumerate()
        .map(|(index, item)| ChartPoint {
            score: item.score_after,
            centipawns: None,
            mate: None,
            y_value: Some(if index % 2 == 0 { 0.35 } else { -0.25 }),
            win_chance: None,
            wdl: None,
            annotation: None,
            quality: item.quality,
            terminal: None,
        })
        .collect();
    let rating = GameRating {
        white_accuracy: Accuracy::from_percent(88.5),
        black_accuracy: Accuracy::from_percent(79.0),
        white_centipawn_loss: Centipawns::new(25.0),
        black_centipawn_loss: Centipawns::new(41.0),
        ..GameRating::default()
    };
    let mut report = GameReport::empty(Revision::from(0));
    report.rating = rating.clone();
    report.phases = vec![PhaseReport {
        phase: GamePhase::Opening,
        plies: moves.len(),
        rating,
    }];
    report.chart = ChartSeries {
        mode: ChartMode::Cp,
        points,
        phases: GamePhases::default(),
        gradient_offset: 0.0,
    };
    report.opening_left = Some(OpeningExit {
        ply: 1,
        move_number: 2,
    });
    report.moves = moves;
    let report = report.with_edits(vec![Edit::SetTag {
        name: "Annotator".to_owned(),
        value: "Kingfisher".to_owned(),
    }]);
    snapshot_for(report)
}

fn long_report(plies: usize) -> ReviewSnapshot {
    let pgn = long_pgn(plies);
    let nodes = node_ids(&pgn);
    let moves: Vec<MoveReport> = nodes
        .iter()
        .enumerate()
        .map(|(index, &node)| MoveReport {
            node,
            side: if index % 2 == 0 {
                Color::White
            } else {
                Color::Black
            },
            san: format!("m{index}"),
            is_null: false,
            score_before: Some(Score::Centipawns(20)),
            score_after: Some(Score::Centipawns(-300)),
            best_move: Some("a3".to_owned()),
            quality: Some(MoveQuality::Blunder),
            accuracy: None,
            centipawn_loss: None,
            phase: GamePhase::Opening,
        })
        .collect();
    let points: Vec<ChartPoint> = moves
        .iter()
        .enumerate()
        .map(|(index, item)| ChartPoint {
            score: item.score_after,
            centipawns: None,
            mate: None,
            y_value: Some(if index % 2 == 0 { 0.4 } else { -0.4 }),
            win_chance: None,
            wdl: None,
            annotation: None,
            quality: item.quality,
            terminal: None,
        })
        .collect();
    let rating = GameRating {
        white_accuracy: Accuracy::from_percent(88.5),
        black_accuracy: Accuracy::from_percent(79.0),
        white_centipawn_loss: Centipawns::new(25.0),
        black_centipawn_loss: Centipawns::new(41.0),
        ..GameRating::default()
    };
    let mut report = GameReport::empty(Revision::from(0));
    report.rating = rating.clone();
    report.phases = vec![PhaseReport {
        phase: GamePhase::Opening,
        plies: moves.len(),
        rating,
    }];
    report.chart = ChartSeries {
        mode: ChartMode::Cp,
        points,
        phases: GamePhases::default(),
        gradient_offset: 0.0,
    };
    report.moves = moves;
    snapshot_for(report)
}

fn review_style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
}

fn open(
    cx: &mut TestAppContext,
    initial: Option<ReviewGameState>,
) -> (Fixture, &mut VisualTestContext) {
    review_style(cx);
    let state = Rc::new(RefCell::new(initial));
    let error = Rc::new(RefCell::new(None));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let access = build_access(&state, &error, &actions);
    let events_handle = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ReviewGameView::new(access, cx);
        view.set_event_handler(move |event, _| events_handle.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    (
        Fixture {
            view,
            state,
            error,
            actions,
            events,
        },
        visual,
    )
}

fn build_access(
    state: &Rc<RefCell<Option<ReviewGameState>>>,
    error: &Rc<RefCell<Option<ReviewError>>>,
    actions: &Rc<RefCell<Vec<ReviewAction>>>,
) -> ReviewAccess {
    let reader = Rc::clone(state);
    let writer = Rc::clone(state);
    let error = Rc::clone(error);
    let actions = Rc::clone(actions);
    ReviewAccess::new(
        move |_| reader.borrow().clone(),
        move |_, action| {
            actions.borrow_mut().push(action.clone());
            if let Some(failure) = error.borrow().clone() {
                return Err(failure);
            }
            let mut guard = writer.borrow_mut();
            let Some(current) = guard.as_mut() else {
                return Ok(None);
            };
            match action {
                ReviewAction::UpdateSettings(settings) => {
                    current.settings = settings.clone();
                }
                ReviewAction::Start => {
                    current.snapshot.status = ReviewStatus::Running;
                    current.snapshot.report = None;
                    current.snapshot.partial = PartialReview::default();
                    if current.snapshot.progress.total == 0 {
                        current.snapshot.progress = ReviewProgress {
                            completed: 0,
                            total: 3,
                        };
                    }
                }
                ReviewAction::Cancel => {
                    current.snapshot.status = ReviewStatus::Cancelled;
                }
                ReviewAction::Resume => {
                    current.snapshot.status = ReviewStatus::Running;
                }
            }
            Ok(guard.clone())
        },
    )
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
}

fn click_debug(visual: &mut VisualTestContext, id: &'static str) {
    draw(visual);
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
    visual.run_until_parked();
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn focus_view(fixture: &Fixture, visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        let handle = fixture.view.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
}

fn command(commands: &[Command], id: CommandId) -> &Command {
    commands
        .iter()
        .find(|command| command.id == id)
        .unwrap_or_else(|| panic!("missing command {id:?}"))
}

fn state(idle: bool) -> ReviewGameState {
    let snapshot = if idle {
        ReviewSnapshot {
            status: ReviewStatus::Idle,
            progress: ReviewProgress::default(),
            partial: PartialReview::default(),
            report: None,
        }
    } else {
        small_report()
    };
    ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![
            ReviewEngineChoice::new("sf", "Stockfish 17", true),
            ReviewEngineChoice::new("missing", "Missing Engine", false),
        ],
        selected_node: NodeId::root(),
        can_start: true,
    }
}

fn node_after_move() -> NodeId {
    let tree = parse_game("1. e4 *").tree;
    tree.main_line().nth(1).unwrap_or_else(NodeId::root)
}

fn partial_with_move() -> PartialReview {
    PartialReview {
        rating: kingfisher_domain::rate_moves::GameRating {
            white_accuracy: Some(
                kingfisher_domain::rate_moves::Accuracy::from_percent(91.5).unwrap(),
            ),
            black_accuracy: Some(
                kingfisher_domain::rate_moves::Accuracy::from_percent(82.0).unwrap(),
            ),
            white_centipawn_loss: Some(
                kingfisher_domain::rate_moves::Centipawns::new(28.0).unwrap(),
            ),
            black_centipawn_loss: Some(
                kingfisher_domain::rate_moves::Centipawns::new(47.0).unwrap(),
            ),
            ..Default::default()
        },
        moves: vec![MoveReport {
            node: node_after_move(),
            side: Color::White,
            san: "e4".to_owned(),
            is_null: false,
            score_before: Some(Score::Centipawns(20)),
            score_after: Some(Score::Centipawns(30)),
            best_move: Some("e4".to_owned()),
            quality: Some(MoveQuality::Good),
            accuracy: None,
            centipawn_loss: None,
            phase: kingfisher_domain::rate_moves::GamePhase::Opening,
        }],
    }
}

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
        "\"label\": \"Game report\"",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Start).key, "F12");
    assert!(command(&commands, CommandId::Start).enabled);
    assert_eq!(command(&commands, CommandId::Cancel).key, "Escape");
    assert!(!command(&commands, CommandId::Cancel).enabled);
    assert!(!command(&commands, CommandId::Resume).enabled);
    assert!(!command(&commands, CommandId::ApplyEdits).enabled);
    assert!(!command(&commands, CommandId::InstallEngine).enabled);

    click_debug(visual, "review-engine-1");
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().settings.engine,
        Some(kingfisher_app::run_engine::EngineId::new("missing"))
    );
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::Start).enabled);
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
        view.change_limit_kind(super::LimitKind::Time, cx);
        view.select_engine(&kingfisher_app::run_engine::EngineId::new("sf"), cx);
        view.toggle_option(0, true, cx);
    });
}

#[gpui::test]
async fn running_progress_partial_cancel_and_resume_use_keys_and_clicks(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Running;
    initial.snapshot.progress = ReviewProgress {
        completed: 1,
        total: 3,
    };
    initial.snapshot.partial = partial_with_move();
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("1 of 3 positions analysed"), "{tree}");
    assert!(tree.contains("Partial results"), "{tree}");
    assert!(tree.contains("1 moves analysed so far"), "{tree}");
    assert!(tree.contains("91.5%"), "{tree}");

    focus_view(&fixture, visual);
    fixture.actions.borrow_mut().clear();
    visual.simulate_keystrokes("f12");
    visual.run_until_parked();
    assert!(fixture.actions.borrow().is_empty());
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Cancel]);
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().snapshot.status,
        ReviewStatus::Cancelled
    );
    draw(visual);
    assert!(visual.debug_bounds("review-stopped").is_some());
    assert!(visual.debug_bounds("review-cancelled-message").is_some());
    assert!(visual.debug_bounds("review-partial-moves").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("Review cancelled"), "{tree}");
    assert!(
        tree.contains("The review was cancelled. Analysed positions are kept."),
        "{tree}"
    );
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::Resume).enabled);
    assert!(command(&commands, CommandId::Start).enabled);

    click_debug(visual, "review-button-Resume");
    assert_eq!(fixture.actions.borrow().last(), Some(&ReviewAction::Resume));
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().snapshot.status,
        ReviewStatus::Running
    );
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
}

#[gpui::test]
async fn cancelled_without_partial_results_shows_waiting_and_restart_works(
    cx: &mut TestAppContext,
) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Cancelled;
    initial.snapshot.progress = ReviewProgress {
        completed: 0,
        total: 0,
    };
    initial.snapshot.partial = PartialReview::default();
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Waiting for the first evaluation"), "{tree}");
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "review-button-Start");
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Start]);
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
}

#[gpui::test]
async fn failed_review_shows_problem_next_step_and_resumes(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Failed(ReviewFailure::Engine(EngineError::NotFound(
        PathBuf::from("/opt/engines/stockfish"),
    )));
    initial.snapshot.progress = ReviewProgress {
        completed: 1,
        total: 2,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Review failed"), "{tree}");
    assert!(tree.contains("Engine program not found"), "{tree}");
    assert!(tree.contains("/opt/engines/stockfish"), "{tree}");
    assert!(tree.contains("Install an engine"), "{tree}");
    assert!(visual.debug_bounds("review-failure-panel").is_some());
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "review-button-Resume");
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Resume]);
}

#[gpui::test]
async fn action_error_is_dismissed_with_its_button_and_failed_save_does_not_start(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, Some(state(true)));
    *fixture.error.borrow_mut() = Some(ReviewError::InvalidOption {
        name: "Threads".to_owned(),
    });
    click_debug(visual, "review-button-Start");
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains("The engine option Threads is invalid."),
        "{tree}"
    );
    assert!(
        tree.contains("Reset the engine options or choose another engine."),
        "{tree}"
    );
    assert!(visual.debug_bounds("review-action-error").is_some());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::DismissError).enabled);
    click_debug(visual, "review-action-error-dismiss");
    draw(visual);
    assert!(visual.debug_bounds("review-action-error").is_none());
}

#[gpui::test]
async fn finished_review_shows_ratings_phases_chart_mistakes_and_actions(cx: &mut TestAppContext) {
    let snapshot = small_report();
    let report = snapshot.report.as_ref().expect("report");
    assert!(!report.moves.is_empty());
    let first_move = report.moves[0].node;
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first_move,
        can_start: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-result").is_some());
    assert!(visual.debug_bounds("review-rating-white").is_some());
    assert!(visual.debug_bounds("review-rating-black").is_some());
    assert!(visual.debug_bounds("review-chart-track").is_some());
    assert!(visual.debug_bounds("review-chart-point-0").is_some());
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
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::ApplyEdits).enabled);
    assert!(command(&commands, CommandId::Start).enabled);

    fixture.events.borrow_mut().clear();
    click_debug(visual, "review-chart-point-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(first_move)]
    );
    click_debug(visual, "review-mistake-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[
            ReviewGameEvent::ShowNode(first_move),
            ReviewGameEvent::ShowNode(first_move)
        ]
    );
    click_debug(visual, "review-button-ApplyEdits");
    assert!(
        fixture
            .events
            .borrow()
            .contains(&ReviewGameEvent::ApplyEdits)
    );
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "review-button-Start");
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Start]);
}

#[gpui::test]
async fn long_review_chart_scrolls_and_mistake_list_only_builds_visible_rows(
    cx: &mut TestAppContext,
) {
    let snapshot = long_report(300);
    let (first_node, mistakes) = {
        let report = snapshot.report.as_ref().expect("report");
        assert_eq!(report.moves.len(), 300);
        let mistakes = report
            .moves
            .iter()
            .filter(|report| {
                matches!(
                    report.quality,
                    Some(MoveQuality::Mistake | MoveQuality::Blunder)
                )
            })
            .count();
        (report.moves[0].node, mistakes)
    };
    assert!(mistakes > 100, "only {mistakes} mistakes");
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first_node,
        can_start: true,
    };
    let (_fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let track = visual
        .debug_bounds("review-chart-track")
        .expect("chart track");
    let scroll = visual
        .debug_bounds("review-chart-scroll")
        .expect("chart scroll");
    assert!(f32::from(track.size.width) > f32::from(scroll.size.width));
    assert!(f32::from(track.size.width) >= 2_000.0);
    assert!(visual.debug_bounds("review-chart-point-299").is_some());
    assert!(visual.debug_bounds("review-mistake-0").is_some());
    assert!(visual.debug_bounds("review-mistake-100").is_none());
    let tree = a11y(visual);
    assert!(!tree.contains("review-mistake-100"), "{tree}");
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

    let snapshot = snapshot_for(GameReport::empty(Revision::from(0)));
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
async fn table_commands_and_start_ready_cover_disabled_and_missing_cases(cx: &mut TestAppContext) {
    review_style(cx);
    let none = build_commands(None, false, Language::English);
    assert!(none.iter().all(|command| !command.enabled));
    let mut initial = state(true);
    initial.can_start = false;
    let unavailable = build_commands(Some(&initial), true, Language::English);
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

#[test]
fn score_accuracy_loss_and_phase_formatting_use_language_rules() {
    assert_eq!(format_score(Language::English, None), "—");
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(0))),
        "0.00"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(120))),
        "+1.20"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(-120))),
        "-1.20"
    );
    assert_eq!(
        format_score(Language::German, Some(Score::Centipawns(120))),
        "+1,20"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Mate(0))),
        "0.00"
    );
    assert_eq!(format_score(Language::English, Some(Score::Mate(3))), "M3");
    assert_eq!(
        format_score(Language::English, Some(Score::Mate(-4))),
        "-M4"
    );
    assert_eq!(format_accuracy(Language::English, 95.5), "95.5%");
    assert_eq!(format_accuracy(Language::German, 95.5), "95,5 %");
    assert_eq!(format_loss(Language::English, 123.45), "1.23");
    assert_eq!(
        phase_name(
            Language::English,
            kingfisher_domain::rate_moves::GamePhase::Opening
        ),
        "Opening"
    );
    assert_eq!(
        phase_name(
            Language::English,
            kingfisher_domain::rate_moves::GamePhase::Middlegame
        ),
        "Middlegame"
    );
    assert_eq!(
        phase_name(
            Language::English,
            kingfisher_domain::rate_moves::GamePhase::Endgame
        ),
        "Endgame"
    );
    assert_eq!(
        phase_name(
            Language::German,
            kingfisher_domain::rate_moves::GamePhase::Middlegame
        ),
        "Mittelspiel"
    );
    assert_eq!(accuracy_text(Language::English, None), "—");
    assert_eq!(loss_text(Language::English, None), "—");
    let rating = small_report();
    let report: &GameReport = rating.report.as_ref().expect("report");
    let phase: &PhaseReport = &report.phases[0];
    assert_eq!(
        accuracy_text(Language::English, phase.rating.white_accuracy),
        format!(
            "{}%",
            crate::translate_text::format_number(
                Language::English,
                phase.rating.white_accuracy.unwrap().value(),
                1
            )
        )
    );
    assert!(
        loss_text(Language::English, phase.rating.black_centipawn_loss)
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    );
}

#[test]
fn every_review_error_and_failure_has_a_message_and_next_step() {
    let errors = vec![
        (ReviewError::EmptyEngine, "No engine is selected."),
        (
            ReviewError::InvalidOption {
                name: "Threads".to_owned(),
            },
            "The engine option Threads is invalid.",
        ),
        (
            ReviewError::InvalidLimit,
            "The search limit must be positive.",
        ),
        (
            ReviewError::InvalidTree,
            "The game line cannot be reviewed.",
        ),
        (
            ReviewError::GameChanged,
            "The game changed while the review was running.",
        ),
        (
            ReviewError::NothingToContinue,
            "There is no stopped review to resume.",
        ),
        (
            ReviewError::Edit(EditError::RootNotRemovable),
            "The report could not be applied to the game.",
        ),
    ];
    for (error, message) in errors {
        let problem = error_problem(Language::English, &error);
        assert_eq!(problem.message, message);
        assert!(!problem.action.is_empty());
        let german = error_problem(Language::German, &error);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
    let failures = vec![
        (
            ReviewFailure::Engine(EngineError::NotFound(PathBuf::from("/x"))),
            "Engine program not found: /x",
        ),
        (
            ReviewFailure::Engine(EngineError::NotExecutable(PathBuf::from("/y"))),
            "The engine program cannot be started: /y",
        ),
        (
            ReviewFailure::Engine(EngineError::NotAnEngine),
            "The program is not a UCI chess engine.",
        ),
        (
            ReviewFailure::Engine(EngineError::Cancelled),
            "The search was cancelled.",
        ),
        (
            ReviewFailure::Engine(EngineError::Silent),
            "The engine did not answer in time.",
        ),
        (
            ReviewFailure::Engine(EngineError::Crashed {
                stderr: vec!["boom".to_owned()],
                stdout: Vec::new(),
            }),
            "The engine crashed during the search.",
        ),
        (
            ReviewFailure::Engine(EngineError::RejectedOption {
                name: "MultiPV".to_owned(),
                reason: OptionRejection::OutOfRange,
            }),
            "The engine rejected the option MultiPV.",
        ),
        (
            ReviewFailure::Engine(EngineError::InvalidRequest),
            "The position could not be sent to the engine.",
        ),
        (
            ReviewFailure::InvalidEvaluation,
            "The engine returned an evaluation that could not be used.",
        ),
        (
            ReviewFailure::JobFailed,
            "The review job stopped unexpectedly.",
        ),
    ];
    for (failure, message) in failures {
        let problem = failure_problem(Language::English, &failure);
        assert_eq!(problem.message, message);
        assert!(!problem.action.is_empty());
        let german = failure_problem(Language::German, &failure);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
}

#[test]
fn quality_labels_cover_all_six_qualities() {
    for quality in MoveQuality::BASIC {
        let label = super::render_mistakes::quality_label(Language::English, quality);
        assert!(!label.is_empty());
        assert!(!super::render_mistakes::quality_label(Language::German, quality).is_empty());
    }
    assert_eq!(
        translate(Language::English, "review.mistakes.title"),
        "Mistakes"
    );
}

#[gpui::test]
async fn chart_handles_empty_non_finite_points_and_keyboard_activation(cx: &mut TestAppContext) {
    let mut snapshot = small_report();
    let first_move = {
        let report = snapshot.report.as_mut().expect("report");
        report.chart.points[0].y_value = None;
        report.chart.points[1].y_value = Some(f64::NAN);
        report.moves[0].best_move = None;
        report.moves[0].node
    };
    let initial = ReviewGameState {
        snapshot,
        settings: ReviewSettings {
            engine: Some(kingfisher_app::run_engine::EngineId::new("sf")),
            limit: ReviewLimit::default(),
            options: ReviewOptions::default(),
        },
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first_move,
        can_start: true,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-chart-point-0").is_some());
    assert!(visual.debug_bounds("review-chart-point-1").is_some());
    assert!(a11y(visual).contains("no better move"));

    fixture.events.borrow_mut().clear();
    for _ in 0..3 {
        visual.update(|window, cx| window.focus_next(cx));
    }
    draw(visual);
    visual.simulate_keystrokes("a");
    visual.simulate_keystrokes("shift-enter");
    visual.run_until_parked();
    assert!(fixture.events.borrow().is_empty());
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(first_move)]
    );
    visual.simulate_keystrokes("space");
    visual.run_until_parked();
    assert_eq!(fixture.events.borrow().len(), 2);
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
async fn running_with_zero_total_progress_uses_complete_bar(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Running;
    initial.snapshot.progress = ReviewProgress::default();
    let (_fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(a11y(visual).contains("0 of 0 positions analysed"));
}

fn long_pgn(plies: usize) -> String {
    let mut position = Chess::default();
    let mut text = String::new();
    for index in 0..plies {
        if index % 2 == 0 {
            text.push_str(&format!("{}. ", index / 2 + 1));
        }
        let uci = match index % 4 {
            0 => "g1f3",
            1 => "g8f6",
            2 => "f3g1",
            _ => "f6g8",
        };
        let parsed: UciMove = uci.parse().expect("uci move");
        let played = parsed.to_move(&position).expect("legal move");
        text.push_str(&shakmaty::san::SanPlus::from_move(position.clone(), played).to_string());
        text.push(' ');
        position = position.play(played).expect("apply move");
    }
    text.push('*');
    text
}
