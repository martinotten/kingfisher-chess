#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::too_many_lines,
    reason = "review view tests drive complete screens, a scripted review runtime and full error tables"
)]
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{
    Focusable, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use kingfisher_app::review_game::{
    GameReport, GameReview, MoveReport, PartialReview, PhaseReport, ReviewEngine, ReviewError,
    ReviewFailure, ReviewLimit, ReviewOptions, ReviewProgress, ReviewRequest, ReviewSettings,
    ReviewSnapshot, ReviewStatus,
};
use kingfisher_app::run_engine::{
    BestMove, EngineBinary, EngineDescription, EngineError, EngineLauncher, EngineLog,
    EngineSession, LineSink, MultiPv, OptionRejection, OptionValue, ScoreBound, SearchEnd,
    SearchLine, SearchRequest,
};
use kingfisher_domain::edit_tree::EditError;
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::{GamePhases, MoveQuality};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Position};

use super::build_commands::{CommandId, build_commands};
use super::draw_chart::{
    ChartGeometry, ChartInk, ChartSample, ChartScene, ChartShape, chart_shapes,
};
use super::format_score::{format_accuracy, format_loss, format_score, phase_name};
use super::read_limit::parse_limit;
use super::read_state::{ReviewEngineChoice, ReviewGameState, start_ready};
use super::render_chart::next_chart_index;
use super::render_mistakes::move_text;
use super::render_rating::{accuracy_text, loss_text};
use super::render_start::{needs_engine, option_label, option_value};
use super::render_status::progress_fraction;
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

struct ScriptedEngine {
    scores: Arc<dyn Fn(usize) -> i32 + Send + Sync>,
}

impl ScriptedEngine {
    fn launcher(&self) -> Arc<dyn EngineLauncher> {
        Arc::new(ScriptedLauncher {
            scores: Arc::clone(&self.scores),
        })
    }
}

struct ScriptedLauncher {
    scores: Arc<dyn Fn(usize) -> i32 + Send + Sync>,
}

impl EngineLauncher for ScriptedLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        _cancel: kingfisher_app::run_jobs::Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let scores = Arc::clone(&self.scores);
        Box::pin(async move {
            Ok(Box::new(ScriptedSession {
                scores,
                description: EngineDescription {
                    name: "Scripted".to_owned(),
                    author: "Tests".to_owned(),
                    options: Vec::new(),
                },
                log: EngineLog::new(8),
            }) as Box<dyn EngineSession>)
        })
    }
}

struct ScriptedSession {
    scores: Arc<dyn Fn(usize) -> i32 + Send + Sync>,
    description: EngineDescription,
    log: EngineLog,
}

impl EngineSession for ScriptedSession {
    fn description(&self) -> &EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        _options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        Box::pin(async move { Ok(()) })
    }

    fn search<'a>(
        &'a mut self,
        request: SearchRequest,
        _cancel: kingfisher_app::run_jobs::Cancel,
        mut on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        let score = (self.scores)(request.moves.len());
        Box::pin(async move {
            let mut position = request.position.clone();
            for played in &request.moves {
                position = position.clone().play(*played).unwrap_or(position);
            }
            let legal = position.legal_moves().iter().copied().collect::<Vec<_>>();
            let candidates = if request.searchmoves.is_empty() {
                legal.clone()
            } else {
                legal
                    .iter()
                    .copied()
                    .filter(|mv| !request.searchmoves.contains(mv))
                    .collect()
            };
            let played = candidates
                .first()
                .copied()
                .or_else(|| request.searchmoves.first().copied())
                .or_else(|| legal.first().copied())
                .unwrap_or_else(|| panic!("position has a legal move"));
            on_line.call(SearchLine {
                multipv: MultiPv::default(),
                depth: 10,
                seldepth: 10,
                nodes: 100,
                nps: 1_000,
                hashfull: 0,
                tbhits: 0,
                time: Duration::from_millis(1),
                score: Score::Centipawns(score),
                bound: ScoreBound::Exact,
                wdl: None,
                pv: vec![played],
            });
            Ok(SearchEnd {
                best_move: BestMove::Move(played),
                ponder: None,
            })
        })
    }

    fn log(&self) -> EngineLog {
        self.log.clone()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {})
    }
}

fn review_snapshot(
    pgn: &str,
    scores: impl Fn(usize) -> i32 + Send + Sync + 'static,
) -> ReviewSnapshot {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime");
    let engine = ScriptedEngine {
        scores: Arc::new(scores),
    };
    let tree = parse_game(pgn).tree;
    let mut review = GameReview::new(engine.launcher(), runtime.handle());
    runtime.block_on(async {
        review
            .start(ReviewRequest {
                tree,
                revision: kingfisher_domain::edit_tree::Revision::from(0),
                engine: ReviewEngine {
                    binary: EngineBinary::new("/scripted/engine"),
                    options: Vec::new(),
                },
                limit: ReviewLimit::Depth { plies: 2 },
                options: ReviewOptions::default(),
            })
            .expect("scripted review starts");
        let mut steps = 0;
        while review.snapshot().is_running() {
            review.changed().await;
            steps += 1;
            assert!(steps < 20_000, "review did not finish");
        }
        review.snapshot()
    })
}

fn small_report() -> ReviewSnapshot {
    review_snapshot("1. e4 e5 2. Ke2 Nc6 *", |index| {
        if (1..=3).contains(&index) { -500 } else { 0 }
    })
}

fn inaccuracy_report() -> ReviewSnapshot {
    review_snapshot(
        "1. e4 e5 2. Nf3 Nc6 *",
        |index| {
            if index == 0 { 20 } else { -60 }
        },
    )
}

fn long_report(plies: usize) -> ReviewSnapshot {
    let pgn = long_pgn(plies);
    review_snapshot(&pgn, |index| if index % 2 == 0 { 0 } else { -500 })
}

fn chart_point(visual: &mut VisualTestContext, index: usize, count: usize) -> Point<Pixels> {
    let bounds = visual.debug_bounds("review-chart").expect("chart bounds");
    let geometry = ChartGeometry::new(f32::from(bounds.size.width));
    let x = geometry.x_for_index(index, count);
    let y = geometry.zero_y();
    point(bounds.origin.x + px(x), bounds.origin.y + px(y))
}

fn key_event(key: &str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers::none(),
            key: key.to_owned(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

fn focused_element(visual: &mut VisualTestContext) -> String {
    let tree = a11y(visual);
    let value: serde_json::Value = serde_json::from_str(&tree).unwrap_or_default();
    let key = value
        .get("gpui_focus")
        .and_then(|item| item.as_str())
        .unwrap_or("");
    value
        .get("nodes")
        .and_then(|nodes| nodes.get(key))
        .and_then(|node| node.get("element_id"))
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_owned()
}

fn aria_selected_for_label(visual: &mut VisualTestContext, needle: &str) -> Option<bool> {
    let tree = a11y(visual);
    let value: serde_json::Value = serde_json::from_str(&tree).unwrap_or_default();
    let nodes = value.get("nodes")?.as_object()?;
    for node in nodes.values() {
        let aria = node.get("aria")?;
        let label = aria
            .get("label")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if (label == needle || label.contains(needle))
            && let Some(selected) = aria.get("selected").and_then(|item| item.as_bool())
        {
            return Some(selected);
        }
    }
    None
}

fn round_quad_background(
    visual: &mut VisualTestContext,
    center: (f32, f32),
    radius: f32,
) -> Option<gpui::Background> {
    let scale = visual.update(|window, _| window.scale_factor());
    let quads = visual.update(|window, _| window.painted_quads());
    quads
        .iter()
        .find(|quad| {
            let width = quad.bounds.size.width.as_f32();
            let height = quad.bounds.size.height.as_f32();
            let cx = quad.bounds.origin.x.as_f32() + width / 2.0;
            let cy = quad.bounds.origin.y.as_f32() + height / 2.0;
            (width - radius * 4.0).abs() < 0.9
                && (height - radius * 4.0).abs() < 0.9
                && (cx - center.0 * scale).abs() < 2.5 * scale
                && (cy - center.1 * scale).abs() < 2.5 * scale
        })
        .map(|quad| quad.background)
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
    let original_snapshot = snapshot.clone();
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first_move,
        can_start: true,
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
    assert_eq!(command(&commands, CommandId::Start).name, "New report");

    fixture.events.borrow_mut().clear();
    click_debug(visual, "review-mistake-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[ReviewGameEvent::ShowNode(first_move)]
    );
    click_debug(visual, "review-button-ApplyEdits");
    assert!(
        fixture
            .events
            .borrow()
            .contains(&ReviewGameEvent::ApplyEdits)
    );
    draw(visual);
    assert!(visual.debug_bounds("review-result-applied").is_some());
    assert!(a11y(visual).contains("Report applied."));
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::ApplyEdits).enabled);
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    draw(visual);
    assert!(visual.debug_bounds("review-result-applied").is_some());
    let mut changed = fixture.state.borrow().clone().expect("state");
    if let Some(report) = changed.snapshot.report.as_mut() {
        report.moves[0].san.push('?');
    }
    fixture.view.update(visual, |view, cx| {
        *fixture.state.borrow_mut() = Some(changed);
        view.refresh(cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("review-result-applied").is_none());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::ApplyEdits).enabled);
    let mut restored = fixture.state.borrow().clone().expect("state");
    restored.snapshot = original_snapshot;
    fixture.view.update(visual, |view, cx| {
        *fixture.state.borrow_mut() = Some(restored);
        view.refresh(cx);
    });
    draw(visual);
    assert!(visual.debug_bounds("review-result-applied").is_none());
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first_node,
        can_start: true,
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
    assert_eq!(
        super::render_mistakes::quality_label(Language::English, MoveQuality::Dubious),
        "Inaccuracy"
    );
}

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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first_move,
        can_start: true,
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: node,
        can_start: true,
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
async fn running_with_zero_total_progress_uses_complete_bar(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Running;
    initial.snapshot.progress = ReviewProgress::default();
    let (_fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(a11y(visual).contains("0 of 0 positions analysed"));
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: node,
        can_start: true,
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
        gpui::Background::from(crate::apply_theme::Theme::current(cx).palette.accent)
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: first,
        can_start: true,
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: node,
        can_start: true,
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
                ink: ChartInk::Accent,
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
    };
    let narrow_shapes = chart_shapes(&narrow, ChartGeometry::new(60.0), origin);
    assert!(
        narrow_shapes
            .iter()
            .all(|shape| !matches!(shape, ChartShape::Dashed { .. }))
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
fn review_mistake_and_limit_helpers_cover_all_branches() {
    let report = MoveReport {
        node: NodeId::root(),
        side: Color::White,
        san: "e4".to_owned(),
        is_null: false,
        score_before: None,
        score_after: None,
        best_move: None,
        quality: Some(MoveQuality::Mistake),
        accuracy: None,
        centipawn_loss: None,
        phase: kingfisher_domain::rate_moves::GamePhase::Opening,
    };
    assert_eq!(move_text(0, &report), "1. e4");
    let black = MoveReport {
        side: Color::Black,
        san: "e5".to_owned(),
        ..report.clone()
    };
    assert_eq!(move_text(1, &black), "1... e5");
    assert_eq!(move_text(20, &report), "11. e4");

    assert_eq!(progress_fraction(ReviewProgress::default()), 1.0);
    assert_eq!(
        progress_fraction(ReviewProgress {
            completed: 1,
            total: 4,
        }),
        0.25
    );
    assert_eq!(
        progress_fraction(ReviewProgress {
            completed: 3,
            total: 4,
        }),
        0.75
    );

    assert_eq!(parse_limit("0", ReviewLimit::Time { millis: 500 }), None);
    assert_eq!(parse_limit("0", ReviewLimit::Depth { plies: 12 }), None);
    assert_eq!(parse_limit("0", ReviewLimit::Nodes { nodes: 100 }), None);
    assert_eq!(
        parse_limit(" 25 ", ReviewLimit::Time { millis: 500 }),
        Some(ReviewLimit::Time { millis: 25 })
    );
    assert_eq!(
        parse_limit("25", ReviewLimit::Depth { plies: 12 }),
        Some(ReviewLimit::Depth { plies: 25 })
    );
    assert_eq!(
        parse_limit("25", ReviewLimit::Nodes { nodes: 100 }),
        Some(ReviewLimit::Nodes { nodes: 25 })
    );
    assert_eq!(parse_limit("abc", ReviewLimit::Time { millis: 500 }), None);

    let labels: Vec<&str> = (0..=5)
        .map(|index| option_label(Language::English, index))
        .collect();
    assert_eq!(
        labels,
        vec![
            "Only mark mistakes and blunders",
            "Add the better move as a variation",
            "Add evaluations to comments",
            "Replace earlier marks and evaluations",
            "Compare with opening book",
            "Compare with opening book",
        ]
    );
    for index in 0..5 {
        assert!(!option_label(Language::German, index).is_empty());
    }
    let first = ReviewOptions {
        only_mark_mistakes: true,
        add_better_variation: false,
        add_evaluations: false,
        overwrite_earlier_marks: true,
        compare_with_book: true,
    };
    let second = ReviewOptions {
        only_mark_mistakes: false,
        add_better_variation: true,
        add_evaluations: true,
        overwrite_earlier_marks: false,
        compare_with_book: false,
    };
    assert!(option_value(&first, 0));
    assert!(!option_value(&first, 1));
    assert!(!option_value(&first, 2));
    assert!(option_value(&first, 3));
    assert!(option_value(&first, 4));
    assert!(!option_value(&second, 0));
    assert!(option_value(&second, 1));
    assert!(option_value(&second, 2));
    assert!(!option_value(&second, 3));
    assert!(!option_value(&second, 4));

    let mut review = state(true);
    assert!(!needs_engine(&review));
    review.settings.engine = None;
    assert!(needs_engine(&review));
    review.settings.engine = Some(kingfisher_app::run_engine::EngineId::new("missing"));
    assert!(needs_engine(&review));
    review.settings.engine = Some(kingfisher_app::run_engine::EngineId::new("sf"));
    assert!(!needs_engine(&review));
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
        engines: vec![ReviewEngineChoice::new("sf", "Stockfish 17", true)],
        selected_node: NodeId::root(),
        can_start: true,
    };
    let (_fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(
        a11y(visual).contains("No mistakes or blunders found."),
        "{}",
        a11y(visual)
    );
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
