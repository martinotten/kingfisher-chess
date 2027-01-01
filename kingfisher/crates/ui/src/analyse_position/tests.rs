use kingfisher_app::run_engine::EngineId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AppContext as _, Entity, Modifiers, ParentElement, Styled, TestAppContext, VisualTestContext,
    px,
};
use kingfisher_app::analyse_position::{
    AnalyseError, AnalysisSnapshot, EngineAnalysis, EngineStatus, EvalArrow, SearchSettings,
    ShownLines, evaluate_bar,
};
use kingfisher_app::run_engine::{EngineError, MultiPv, OptionRejection, ScoreBound, SearchLine};
use kingfisher_domain::position_score::Score;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position, Square};

use super::format_score::{format_score, format_speed, score_aria, score_for_position};
use super::{
    AnalysisAccess, AnalysisAction, AnalysisEvent, AnalysisView, EvalBar, LineKey, UPDATE_INTERVAL,
    arrow_width, build_board_arrows, top_score,
};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::draw_board::{Orientation, ShapeColor};
use crate::translate_text::{Language, translate};

struct Fixture {
    view: Entity<AnalysisView>,
    state: Rc<RefCell<AnalysisSnapshot>>,
    error: Rc<RefCell<Option<AnalyseError>>>,
    events: Rc<RefCell<Vec<AnalysisEvent>>>,
    gone: Rc<Cell<bool>>,
}

fn start() -> Chess {
    Chess::new()
}

fn pv(start: &Chess, ucis: &[&str]) -> Vec<Move> {
    let mut position = start.clone();
    let mut moves = Vec::new();
    for text in ucis {
        let parsed: UciMove = text.parse().expect("uci");
        let mv = parsed.to_move(&position).expect("legal");
        let Ok(next) = position.clone().play(mv) else {
            break;
        };
        moves.push(mv);
        position = next;
    }
    moves
}

#[derive(Clone, Copy)]
struct LineSpec {
    rank: u16,
    depth: u32,
    nps: u64,
    score: Score,
}

fn line(start: &Chess, spec: LineSpec, ucis: &[&str]) -> SearchLine {
    SearchLine {
        multipv: MultiPv::new(spec.rank).unwrap_or_default(),
        depth: spec.depth,
        seldepth: spec.depth + 4,
        nodes: spec.nps * 2,
        nps: spec.nps,
        hashfull: 100,
        tbhits: 0,
        time: Duration::from_millis(800),
        score: spec.score,
        bound: ScoreBound::Exact,
        wdl: None,
        pv: pv(start, ucis),
    }
}

struct EngineSpec {
    status: EngineStatus,
    lines: ShownLines,
    line_count: u16,
}

fn engine(name: &str, enabled: bool, spec: EngineSpec) -> EngineAnalysis {
    EngineAnalysis {
        id: EngineId::new(name),
        name: name.to_owned(),
        settings: SearchSettings {
            lines: MultiPv::new(spec.line_count.max(1)).unwrap_or_default(),
            ..SearchSettings::default()
        },
        enabled,
        status: spec.status,
        lines: spec.lines,
    }
}

fn ready_engine(start: &Chess) -> EngineAnalysis {
    let lines = vec![
        line(
            start,
            LineSpec {
                rank: 1,
                depth: 24,
                nps: 1_254_000,
                score: Score::Centipawns(38),
            },
            &["e2e4", "e7e5", "g1f3", "b8c6"],
        ),
        line(
            start,
            LineSpec {
                rank: 2,
                depth: 23,
                nps: 1_254_000,
                score: Score::Centipawns(-15),
            },
            &["d2d4", "g8f6"],
        ),
    ];
    engine(
        "Stockfish 17.1",
        true,
        EngineSpec {
            status: EngineStatus::Finished,
            lines: ShownLines::Ready {
                position: start.clone(),
                lines,
            },
            line_count: 2,
        },
    )
}

fn waiting_engine(start: &Chess, name: &str) -> EngineAnalysis {
    engine(
        name,
        true,
        EngineSpec {
            status: EngineStatus::Running,
            lines: ShownLines::Waiting {
                position: start.clone(),
            },
            line_count: 2,
        },
    )
}

fn failed_engine(start: &Chess) -> EngineAnalysis {
    engine(
        "Komodo Dragon 3.3",
        true,
        EngineSpec {
            status: EngineStatus::Failed(EngineError::Silent),
            lines: ShownLines::Empty {
                position: start.clone(),
            },
            line_count: 1,
        },
    )
}

fn off_engine(start: &Chess) -> EngineAnalysis {
    engine(
        "Fairy-Stockfish 14",
        false,
        EngineSpec {
            status: EngineStatus::Off,
            lines: ShownLines::Empty {
                position: start.clone(),
            },
            line_count: 1,
        },
    )
}

fn thinking_engine(start: &Chess) -> EngineAnalysis {
    engine(
        "Mate Engine",
        true,
        EngineSpec {
            status: EngineStatus::Running,
            lines: ShownLines::Ready {
                position: start.clone(),
                lines: vec![line(
                    start,
                    LineSpec {
                        rank: 1,
                        depth: 18,
                        nps: 500,
                        score: Score::Mate(4),
                    },
                    &["e2e4"],
                )],
            },
            line_count: 1,
        },
    )
}

fn no_moves_engine(start: &Chess) -> EngineAnalysis {
    engine(
        "No Moves",
        true,
        EngineSpec {
            status: EngineStatus::Running,
            lines: ShownLines::NoLegalMoves {
                position: start.clone(),
            },
            line_count: 1,
        },
    )
}

fn open(cx: &mut TestAppContext, snapshot: AnalysisSnapshot) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let state = Rc::new(RefCell::new(snapshot));
    let error = Rc::new(RefCell::new(None));
    let gone = Rc::new(Cell::new(false));
    let access = build_access(&state, &error, &gone);
    let events = Rc::new(RefCell::new(Vec::new()));
    let events_handle = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = AnalysisView::new(access, cx);
        let events_handle = Rc::clone(&events_handle);
        view.set_event_handler(move |event, _| events_handle.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    (
        Fixture {
            view,
            state,
            error,
            events,
            gone,
        },
        visual,
    )
}

fn build_access(
    state: &Rc<RefCell<AnalysisSnapshot>>,
    error: &Rc<RefCell<Option<AnalyseError>>>,
    gone: &Rc<Cell<bool>>,
) -> AnalysisAccess {
    let reader = Rc::clone(state);
    let writer = Rc::clone(state);
    let error_reader = Rc::clone(error);
    let gone_reader = Rc::clone(gone);
    AnalysisAccess::new(
        move |_| (!gone_reader.get()).then(|| reader.borrow().clone()),
        move |_, action| apply_action(&writer, &error_reader, action),
    )
}

fn apply_action(
    state: &Rc<RefCell<AnalysisSnapshot>>,
    error: &Rc<RefCell<Option<AnalyseError>>>,
    action: &AnalysisAction,
) -> Result<Option<AnalysisSnapshot>, AnalyseError> {
    if let Some(failure) = error.borrow().clone() {
        return Err(failure);
    }
    let mut guard = state.borrow_mut();
    let AnalysisAction::SetEngineEnabled { engine, enabled } = action;
    if let Some(item) = guard.engines.iter_mut().find(|item| &item.id == engine) {
        item.enabled = *enabled;
        item.status = if *enabled {
            EngineStatus::Starting
        } else {
            EngineStatus::Off
        };
    }
    Ok(Some(guard.clone()))
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn leak(id: String) -> &'static str {
    Box::leak(id.into_boxed_str())
}

fn assert_tree_contains(tree: &str, expected: &[&str]) {
    for text in expected {
        assert!(tree.contains(text), "missing {text} in {tree}");
    }
}

fn mixed_snapshot() -> AnalysisSnapshot {
    let start = start();
    let engines = vec![
        ready_engine(&start),
        waiting_engine(&start, "Lc0 0.31.0"),
        failed_engine(&start),
        thinking_engine(&start),
        no_moves_engine(&start),
        off_engine(&start),
        engine(
            "Off While Enabled",
            true,
            EngineSpec {
                status: EngineStatus::Off,
                lines: ShownLines::Empty {
                    position: start.clone(),
                },
                line_count: 1,
            },
        ),
        engine(
            "Starting Engine",
            true,
            EngineSpec {
                status: EngineStatus::Starting,
                lines: ShownLines::Waiting {
                    position: start.clone(),
                },
                line_count: 1,
            },
        ),
    ];
    AnalysisSnapshot {
        position: start,
        engines,
    }
}

#[gpui::test]
async fn renders_engine_values_lines_states_and_errors(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, mixed_snapshot());
    assert!(visual.debug_bounds("analysis-view").is_some());
    let tree = a11y(visual);
    assert_tree_contains(
        &tree,
        &[
            "\"label\": \"Analysis\"",
            "\"label\": \"Engine Stockfish 17.1\"",
            "\"label\": \"Done\"",
            "\"label\": \"Loading\"",
            "\"label\": \"Failed\"",
            "\"label\": \"Off\"",
            "\"label\": \"Thinking\"",
            "+0.38",
            "-0.15",
            "M4",
            "1.3M/s",
            "1. e4",
            "e5",
            "2. Nf3",
            "The engine did not answer in time.",
            "Turn the engine off and on again.",
            "No legal moves in this position.",
            "\"label\": \"Depth: 24\"",
            "\"label\": \"Score: +0.38\"",
        ],
    );
    let score = fixture
        .view
        .read_with(visual, |view, _| view.snapshot().and_then(top_score));
    assert_eq!(score, Some(Score::Centipawns(38)));
}

#[test]
fn formats_scores_and_aria_in_both_languages() {
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(-120))),
        "-1.20"
    );
    assert_eq!(
        format_score(Language::German, Some(Score::Centipawns(120))),
        "+1,20"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Mate(-3))),
        "-M3"
    );
    assert_eq!(format_score(Language::English, None), "—");
    assert_eq!(
        format_score(Language::English, Some(Score::Mate(0))),
        "0.00"
    );
    assert_eq!(
        format_score(
            Language::English,
            Some(Score::Mate(0).resolve_mate_zero(Color::White))
        ),
        "-M1"
    );
    assert_eq!(
        format_score(
            Language::English,
            Some(Score::Mate(0).resolve_mate_zero(Color::Black))
        ),
        "M1"
    );
    assert_eq!(
        score_aria(Language::English, Some(Score::Mate(2))),
        "Evaluation M2"
    );
}

#[test]
fn format_speed_and_checkmate_mate_zero_are_resolved() {
    assert_eq!(format_speed(Language::English, 1_500), "1.5k/s");
    let mut mate = start();
    for uci in ["f2f3", "e7e5", "g2g4", "d8h4"] {
        mate = position_after(&mate, uci);
    }
    assert!(mate.is_checkmate());
    assert_eq!(score_for_position(Score::Mate(0), &mate), Score::Mate(-1));
}

#[gpui::test]
async fn no_engines_empty_state_button_reports_install_event(cx: &mut TestAppContext) {
    let snapshot = AnalysisSnapshot {
        position: start(),
        engines: Vec::new(),
    };
    let (fixture, visual) = open(cx, snapshot);
    let tree = a11y(visual);
    assert!(
        tree.contains("\"label\": \"No engine installed\""),
        "{tree}"
    );
    assert!(tree.contains("\"label\": \"Install engine\""), "{tree}");
    let button = visual
        .debug_bounds("analysis-install-engine")
        .expect("install button");
    visual.simulate_click(button.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[AnalysisEvent::InstallEngine]
    );
    assert_eq!(
        translate(Language::German, "analysis.empty.title"),
        "Keine Engine installiert"
    );
}

#[gpui::test]
async fn clicking_and_keyboard_activate_line_moves_with_prefix_moves(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let id = leak("analysis-token-Stockfish 17.1-0-1".to_owned());
    let token = visual.debug_bounds(id).expect("second token bounds");
    visual.simulate_click(token.center(), Modifiers::none());
    let last = last_line_moves(&fixture);
    assert_eq!(last.len(), 2);
    assert_eq!(last.last().map(|mv| mv.to()), Some(Square::E5));
    fixture.events.borrow_mut().clear();
    let id = leak("analysis-token-Stockfish 17.1-0-0".to_owned());
    let token = visual.debug_bounds(id).expect("first token bounds");
    visual.simulate_click(token.center(), Modifiers::none());
    assert_eq!(last_line_moves(&fixture).len(), 1);
}

#[gpui::test]
async fn line_is_one_stop_and_arrow_keys_choose_then_enter_plays(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let first = leak("analysis-token-Stockfish 17.1-0-0".to_owned());
    let bounds = visual.debug_bounds(first).expect("first token bounds");
    visual.simulate_click(bounds.center(), Modifiers::none());
    let first_line = ("Stockfish 17.1".to_owned(), 0);
    let second_line = ("Stockfish 17.1".to_owned(), 1);
    assert_eq!(focused_line(&fixture, visual), Some(first_line.clone()));
    visual.update(|window, cx| window.focus_next(cx));
    assert_eq!(focused_line(&fixture, visual), Some(second_line));
    visual.update(|window, cx| window.focus_prev(cx));
    assert_eq!(focused_line(&fixture, visual), Some(first_line));
    let context = visual.update(|window, _| window.context_stack());
    assert!(context.iter().any(|entry| {
        entry
            .primary()
            .is_some_and(|primary| primary.key.as_ref() == "analysis_line")
    }));
    fixture.events.borrow_mut().clear();
    visual.simulate_keystrokes("right");
    assert!(fixture.events.borrow().is_empty());
    visual.simulate_keystrokes("enter");
    let last = last_line_moves(&fixture);
    assert_eq!(last.len(), 2);
    assert_eq!(last.last().map(|mv| mv.to()), Some(Square::E5));
    fixture.events.borrow_mut().clear();
    visual.simulate_keystrokes("left");
    assert!(fixture.events.borrow().is_empty());
    visual.simulate_keystrokes("enter");
    assert_eq!(last_line_moves(&fixture).len(), 1);
}

#[gpui::test]
async fn keyboard_toggles_engine_switches_and_ignores_other_keys(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    visual.update(|window, cx| window.focus_next(cx));
    visual.simulate_keystrokes("a");
    visual.run_until_parked();
    assert!(fixture.state.borrow().engines[0].enabled);
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(!fixture.state.borrow().engines[0].enabled);
    visual.simulate_keystrokes("space");
    visual.run_until_parked();
    assert!(fixture.state.borrow().engines[0].enabled);
}

#[gpui::test]
async fn duplicate_pending_cooldown_and_missing_display_are_safe(cx: &mut TestAppContext) {
    let (a, b, c) = snapshot_variants();
    let (fixture, visual) = open(cx, a);
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(b.clone(), cx));
    fixture
        .view
        .update(visual, |view, cx| view.start_cooldown(cx));
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(c.clone(), cx));
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(c.clone(), cx));
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.pending.is_some())
    );
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    fixture.gone.set(true);
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    let _ = b;
}

#[gpui::test]
async fn emit_event_without_handler_and_missing_update_are_harmless(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let state = Rc::new(RefCell::new(snapshot));
    let reader = Rc::clone(&state);
    let access = AnalysisAccess::new(move |_| Some(reader.borrow().clone()), |_, _| Ok(None));
    let (view, visual) = cx.add_window_view(move |_, cx| AnalysisView::new(access, cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    view.update(visual, |view, cx| {
        view.emit_event(AnalysisEvent::InstallEngine, cx);
    });
    let switch = visual
        .debug_bounds("analysis-switch-Stockfish 17.1")
        .expect("switch");
    visual.simulate_click(switch.center(), Modifiers::none());
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| view.snapshot().is_none()));
    assert!(visual.debug_bounds("analysis-view-missing").is_some());
}

#[gpui::test]
async fn empty_pv_line_ignores_unhandled_and_modified_keys(cx: &mut TestAppContext) {
    let start = start();
    let lines = vec![SearchLine {
        multipv: MultiPv::new(1).unwrap_or_default(),
        depth: 10,
        seldepth: 12,
        nodes: 10,
        nps: 500,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(1),
        score: Score::Centipawns(0),
        bound: ScoreBound::Exact,
        wdl: None,
        pv: Vec::new(),
    }];
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![engine(
            "Empty Line",
            true,
            EngineSpec {
                status: EngineStatus::Finished,
                lines: ShownLines::Ready {
                    position: start,
                    lines,
                },
                line_count: 1,
            },
        )],
    };
    let (fixture, visual) = open(cx, snapshot);
    visual.update(|window, cx| window.focus_next(cx));
    visual.update(|window, cx| window.focus_next(cx));
    visual.update(|window, cx| window.focus_next(cx));
    assert_eq!(
        focused_line(&fixture, visual),
        Some(("Empty Line".to_owned(), 0))
    );
    visual.simulate_keystrokes("right");
    visual.simulate_keystrokes("enter");
    visual.simulate_keystrokes("shift-right");
    visual.simulate_keystrokes("x");
    assert!(fixture.events.borrow().is_empty());
}

fn focused_line(fixture: &Fixture, visual: &mut VisualTestContext) -> Option<(String, usize)> {
    visual.update(|window, cx| {
        let view = fixture.view.read(cx);
        view.line_focus.iter().find_map(|(key, handle)| {
            handle
                .contains_focused(window, cx)
                .then(|| (key.engine.as_str().to_owned(), key.index))
        })
    })
}

fn line_cursor(
    fixture: &Fixture,
    visual: &mut VisualTestContext,
    engine: &str,
    index: usize,
) -> Option<usize> {
    let key = LineKey {
        engine: EngineId::new(engine),
        index,
    };
    visual.update(|window, cx| fixture.view.read(cx).line_cursor(&key, window, cx))
}

#[gpui::test]
async fn token_choice_is_only_visible_on_the_focused_line(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    assert!(!visual.update(|window, cx| fixture.view.read(cx).line_focused(window, cx)));
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 0), None);
    let token = visual
        .debug_bounds("analysis-token-Stockfish 17.1-0-1")
        .expect("second token");
    visual.simulate_click(token.center(), Modifiers::none());
    assert!(visual.update(|window, cx| fixture.view.read(cx).line_focused(window, cx)));
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 0), Some(1));
    let other = visual
        .debug_bounds("analysis-token-Stockfish 17.1-1-0")
        .expect("other line token");
    visual.simulate_click(other.center(), Modifiers::none());
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 0), None);
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 1), Some(0));
}

fn position_after(start: &Chess, uci: &str) -> Chess {
    let moves = pv(start, &[uci]);
    let mut position = start.clone();
    for mv in moves {
        position = position.play(mv).expect("legal");
    }
    position
}

#[gpui::test]
async fn click_uses_the_move_pressed_even_when_the_line_changes_before_release(
    cx: &mut TestAppContext,
) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let token = visual
        .debug_bounds("analysis-token-Stockfish 17.1-0-1")
        .expect("second token");
    visual.simulate_mouse_down(token.center(), gpui::MouseButton::Left, Modifiers::none());
    let mut moved = fixture.view.read_with(visual, |view, _| {
        view.snapshot().cloned().expect("snapshot")
    });
    if let Some(engine) = moved.engines.first_mut()
        && let ShownLines::Ready { lines, .. } = &mut engine.lines
    {
        lines[0].pv = pv(&start, &["d2d4", "g8f6"]);
    }
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(moved, cx));
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    visual.simulate_mouse_up(token.center(), gpui::MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(last_line_moves(&fixture), pv(&start, &["e2e4", "e7e5"]));
}

#[gpui::test]
async fn position_change_resets_the_cursor(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let token = visual
        .debug_bounds("analysis-token-Stockfish 17.1-0-1")
        .expect("second token");
    visual.simulate_click(token.center(), Modifiers::none());
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 0), Some(1));
    let mut moved = fixture.view.read_with(visual, |view, _| {
        view.snapshot().cloned().expect("snapshot")
    });
    moved.position = position_after(&start, "e2e4");
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(moved, cx));
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 0), Some(0));
}

#[gpui::test]
async fn stale_line_focus_and_cursors_are_dropped(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let token = visual
        .debug_bounds("analysis-token-Stockfish 17.1-0-1")
        .expect("second token");
    visual.simulate_click(token.center(), Modifiers::none());
    let other = visual
        .debug_bounds("analysis-token-Stockfish 17.1-1-0")
        .expect("other line token");
    visual.simulate_click(other.center(), Modifiers::none());
    let mut one_line = fixture.view.read_with(visual, |view, _| {
        view.snapshot().cloned().expect("snapshot")
    });
    if let Some(engine) = one_line.engines.first_mut() {
        engine.settings.lines = MultiPv::new(1).unwrap_or_default();
        if let ShownLines::Ready { lines, .. } = &mut engine.lines {
            lines.truncate(1);
        }
    }
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(one_line, cx));
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    let stale = fixture.view.read_with(visual, |view, _| {
        (
            view.line_focus.len(),
            view.line_focus.keys().any(|key| key.index == 1),
            view.line_cursors.keys().any(|key| key.index == 1),
            view.line_cursors
                .get(&LineKey {
                    engine: EngineId::new("Stockfish 17.1"),
                    index: 0,
                })
                .copied(),
        )
    });
    assert_eq!(stale, (1, false, false, Some(1)));
    assert_eq!(line_cursor(&fixture, visual, "Stockfish 17.1", 0), None);
}

fn last_line_moves(fixture: &Fixture) -> Vec<Move> {
    let events = fixture.events.borrow();
    let Some(AnalysisEvent::PlayLine { moves }) = events.last() else {
        panic!("expected PlayLine");
    };
    moves.clone()
}

#[gpui::test]
async fn switches_toggle_engines_and_action_errors_show_messages(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let switch_id = leak("analysis-switch-Stockfish 17.1".to_owned());
    let switch = visual.debug_bounds(switch_id).expect("switch bounds");
    visual.simulate_click(switch.center(), Modifiers::none());
    visual.run_until_parked();
    assert!(!fixture.state.borrow().engines[0].enabled);
    assert!(a11y(visual).contains("\"label\": \"Off\""));
    fixture.state.borrow_mut().engines[0].enabled = true;
    *fixture.error.borrow_mut() = Some(AnalyseError::UnknownEngine(EngineId::new("Ghost")));
    visual.simulate_click(switch.center(), Modifiers::none());
    visual.run_until_parked();
    let tree = a11y(visual);
    assert_tree_contains(
        &tree,
        &[
            "Engine Ghost is not part of this tab.",
            "Add the engine again to the engine list.",
        ],
    );
    let dismiss = visual
        .debug_bounds("analysis-error-dismiss")
        .expect("dismiss bounds");
    visual.simulate_click(dismiss.center(), Modifiers::none());
    assert!(visual.debug_bounds("analysis-action-error").is_none());
}

#[gpui::test]
async fn updates_are_throttled_and_unchanged_state_does_nothing(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let empty = AnalysisSnapshot {
        position: Chess::new(),
        engines: Vec::new(),
    };
    fixture
        .view
        .update(visual, |view, cx| view.receive_snapshot(empty, cx));
    assert_eq!(draws(&fixture, visual), 1);
    fixture.view.update(visual, |view, cx| {
        let mut next = view.snapshot().cloned().expect("snapshot");
        next.engines = vec![ready_engine(&start)];
        view.receive_snapshot(next, cx);
    });
    assert_eq!(draws(&fixture, visual), 1);
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    assert_eq!(draws(&fixture, visual), 2);
    fixture.view.update(visual, |view, cx| {
        let same = view.snapshot().cloned().expect("snapshot");
        view.receive_snapshot(same, cx);
        view.refresh(cx);
    });
    assert_eq!(draws(&fixture, visual), 2);
    fixture.gone.set(true);
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.run_until_parked();
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
}

fn snapshot_variants() -> (AnalysisSnapshot, AnalysisSnapshot, AnalysisSnapshot) {
    let start = start();
    let a = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let mut b = a.clone();
    for engine in &mut b.engines {
        engine.enabled = !engine.enabled;
    }
    let c = AnalysisSnapshot {
        position: start,
        engines: Vec::new(),
    };
    (a, b, c)
}

#[gpui::test]
async fn stale_pending_snapshot_is_dropped_when_latest_matches_displayed(cx: &mut TestAppContext) {
    let (a, b, c) = snapshot_variants();
    let (fixture, visual) = open(cx, a);
    fixture.view.update(visual, |view, cx| {
        view.receive_snapshot(c.clone(), cx);
        view.receive_snapshot(b.clone(), cx);
        view.receive_snapshot(c.clone(), cx);
    });
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.pending.is_none())
    );
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    assert_eq!(draws(&fixture, visual), 1);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().cloned()),
        Some(c)
    );
}

#[gpui::test]
async fn missing_tab_clears_pending_snapshot(cx: &mut TestAppContext) {
    let (a, b, c) = snapshot_variants();
    let (fixture, visual) = open(cx, a);
    fixture.view.update(visual, |view, cx| {
        view.receive_snapshot(c, cx);
        view.receive_snapshot(b, cx);
    });
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.pending.is_some())
    );
    fixture.gone.set(true);
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.pending.is_none())
    );
}

fn draws(fixture: &Fixture, visual: &mut VisualTestContext) -> u64 {
    fixture.view.read_with(visual, |view, _| view.draws)
}

fn updated_ready(start: &Chess) -> EngineAnalysis {
    engine(
        "Stockfish 17.1",
        true,
        EngineSpec {
            status: EngineStatus::Finished,
            lines: ShownLines::Ready {
                position: start.clone(),
                lines: vec![line(
                    start,
                    LineSpec {
                        rank: 1,
                        depth: 30,
                        nps: 2_000_000,
                        score: Score::Mate(-1),
                    },
                    &["e2e4"],
                )],
            },
            line_count: 1,
        },
    )
}

fn updated_lc0(start: &Chess) -> EngineAnalysis {
    let lines = vec![
        line(
            start,
            LineSpec {
                rank: 1,
                depth: 29,
                nps: 9_000_000,
                score: Score::Centipawns(-1200),
            },
            &["d2d4"],
        ),
        line(
            start,
            LineSpec {
                rank: 2,
                depth: 28,
                nps: 9_000_000,
                score: Score::Centipawns(5),
            },
            &["c2c4"],
        ),
    ];
    engine(
        "Lc0 0.31.0",
        true,
        EngineSpec {
            status: EngineStatus::Finished,
            lines: ShownLines::Ready {
                position: start.clone(),
                lines,
            },
            line_count: 2,
        },
    )
}

#[gpui::test]
async fn fixed_widths_and_reserved_line_slots_do_not_shift(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start), waiting_engine(&start, "Lc0 0.31.0")],
    };
    let (fixture, visual) = open(cx, snapshot);
    let widths = stat_widths(visual);
    let lines_id = leak("analysis-lines-Lc0 0.31.0".to_owned());
    let before = visual.debug_bounds(lines_id).map(|b| b.size.height);
    fixture.view.update(visual, |view, cx| {
        let mut next = view.snapshot().cloned().expect("snapshot");
        next.engines = vec![updated_ready(&start), updated_lc0(&start)];
        view.receive_snapshot(next, cx);
    });
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    assert_eq!(stat_widths(visual), widths);
    assert_eq!(visual.debug_bounds(lines_id).map(|b| b.size.height), before);
}

#[gpui::test]
async fn line_area_height_matches_the_reserved_slots_and_gaps(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![
            engine(
                "One Slot",
                true,
                EngineSpec {
                    status: EngineStatus::Running,
                    lines: ShownLines::Waiting {
                        position: start.clone(),
                    },
                    line_count: 1,
                },
            ),
            engine(
                "Three Slots",
                true,
                EngineSpec {
                    status: EngineStatus::Running,
                    lines: ShownLines::Waiting { position: start },
                    line_count: 3,
                },
            ),
        ],
    };
    let (_fixture, visual) = open(cx, snapshot);
    let one = visual
        .debug_bounds("analysis-lines-One Slot")
        .expect("one slot area")
        .size
        .height;
    let three = visual
        .debug_bounds("analysis-lines-Three Slots")
        .expect("three slot area")
        .size
        .height;
    assert_eq!(f32::from(one), 46.0);
    assert_eq!(f32::from(three), 146.0);
}

fn stat_widths(visual: &mut VisualTestContext) -> [Option<gpui::Pixels>; 3] {
    [
        visual
            .debug_bounds("analysis-stat-76")
            .map(|b| b.size.width),
        visual
            .debug_bounds("analysis-stat-58")
            .map(|b| b.size.width),
        visual
            .debug_bounds("analysis-stat-84")
            .map(|b| b.size.width),
    ]
}

#[gpui::test]
async fn eval_bar_shows_number_mate_orientation_and_accessibility(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let (view, visual) = cx.add_window_view(|_, cx| {
        let bar = cx.new(|_| EvalBar::new(Orientation::WhiteBottom));
        Root { bar }
    });
    visual.simulate_accessibility_activation();
    view.update(visual, |root, cx| {
        root.bar.update(cx, |bar, cx| {
            bar.set_score(Some(Score::Centipawns(200)), cx)
        });
    });
    visual.run_until_parked();
    let tree = a11y(visual);
    assert_tree_contains(
        &tree,
        &["\"role\": \"ProgressIndicator\"", "Evaluation: +2.00"],
    );
    let white_percent = view.read_with(visual, |root, cx| root.bar.read(cx).white_percent());
    let expected = evaluate_bar(Score::Centipawns(200)).white_percent;
    assert!((white_percent - expected).abs() < 0.001);
    view.update(visual, |root, cx| {
        root.bar.update(cx, |bar, cx| {
            bar.set_orientation(Orientation::BlackBottom, cx);
            bar.set_score(Some(Score::Mate(3)), cx);
        });
    });
    visual.run_until_parked();
    assert!(a11y(visual).contains("Evaluation: M3"));
    assert!(visual.debug_bounds("eval-bar").is_some());
    view.update(visual, |root, cx| {
        root.bar.update(cx, |bar, cx| bar.set_score(None, cx));
    });
    visual.run_until_parked();
    assert_eq!(
        view.read_with(visual, |root, cx| root.bar.read(cx).score()),
        None
    );
    assert!(a11y(visual).contains("No evaluation"));
    visual.update(|_, cx| cx.set_reduce_motion(true));
    view.update(visual, |root, cx| {
        root.bar
            .update(cx, |bar, cx| bar.set_score(Some(Score::Mate(-2)), cx));
    });
    visual.run_until_parked();
    assert!(a11y(visual).contains("Evaluation: -M2"));
}

#[gpui::test]
async fn eval_bar_exposes_and_clears_the_current_score(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let (view, visual) = cx.add_window_view(|_, cx| {
        let bar = cx.new(|_| EvalBar::new(Orientation::WhiteBottom));
        Root { bar }
    });
    visual.simulate_accessibility_activation();
    assert_eq!(
        view.read_with(visual, |root, cx| root.bar.read(cx).score()),
        None
    );
    view.update(visual, |root, cx| {
        root.bar.update(cx, |bar, cx| {
            bar.set_score(Some(Score::Centipawns(200)), cx)
        });
    });
    assert_eq!(
        view.read_with(visual, |root, cx| root.bar.read(cx).score()),
        Some(Score::Centipawns(200))
    );
    assert_eq!(
        view.read_with(visual, |root, cx| root.bar.read(cx).orientation()),
        Orientation::WhiteBottom
    );
    view.update(visual, |root, cx| {
        root.bar.update(cx, |bar, cx| {
            bar.set_orientation(Orientation::BlackBottom, cx)
        });
    });
    assert_eq!(
        view.read_with(visual, |root, cx| root.bar.read(cx).orientation()),
        Orientation::BlackBottom
    );
    view.update(visual, |root, cx| {
        root.bar.update(cx, |bar, cx| bar.set_score(None, cx));
    });
    assert_eq!(
        view.read_with(visual, |root, cx| root.bar.read(cx).score()),
        None
    );
}

struct Root {
    bar: Entity<EvalBar>,
}

impl gpui::Render for Root {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div().size(px(100.0)).child(self.bar.clone())
    }
}

#[test]
fn error_problems_use_the_shared_notice_value() {
    let problem = crate::report_problem::Problem::new("Engine missing", "Install it");
    assert_eq!(problem.message, "Engine missing");
    assert_eq!(problem.action, "Install it");
}

#[test]
fn errors_format_every_variant_and_suggest_a_next_step() {
    for language in [Language::English, Language::German] {
        assert_analyse_errors(language);
        assert_engine_errors(language);
    }
}

fn assert_analyse_errors(language: Language) {
    for error in [
        AnalyseError::UnknownEngine(EngineId::new("x")),
        AnalyseError::DuplicateEngine(EngineId::new("x")),
        AnalyseError::IllegalMove,
    ] {
        let problem = super::translate_errors::analyse_error_problem(language, &error);
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        assert!(!crate::report_problem::aria_label(language, &problem).is_empty());
    }
}

fn engine_errors() -> Vec<EngineError> {
    vec![
        EngineError::NotFound("/missing".into()),
        EngineError::NotExecutable("/plain".into()),
        EngineError::NotAnEngine,
        EngineError::Cancelled,
        EngineError::Silent,
        EngineError::Crashed {
            stderr: vec!["bad".into()],
            stdout: Vec::new(),
        },
        EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::WrongType,
        },
        EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::OutOfRange,
        },
        EngineError::RejectedOption {
            name: "Style".into(),
            reason: OptionRejection::InvalidChoice,
        },
        EngineError::RejectedOption {
            name: "Path".into(),
            reason: OptionRejection::InvalidText,
        },
        EngineError::InvalidRequest,
    ]
}

fn assert_engine_errors(language: Language) {
    for error in engine_errors() {
        let problem = super::translate_errors::engine_error_problem(language, &error);
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        assert!(!crate::report_problem::aria_label(language, &problem).is_empty());
    }
}

fn arrow(slot: usize, best: bool, loss: f64, to: Square) -> EvalArrow {
    EvalArrow {
        from: Square::E2,
        to,
        slot,
        best,
        win_chance_loss: loss,
    }
}

#[test]
fn arrows_follow_ui_colour_for_best_and_weaker_lines() {
    let arrows = vec![
        arrow(0, true, 0.0, Square::E4),
        arrow(1, false, 1.0, Square::D4),
        arrow(2, false, 5.0, Square::C4),
        arrow(3, false, 10.0, Square::B4),
        arrow(4, false, 0.0, Square::A4),
    ];
    let built = build_board_arrows(&arrows);
    assert_eq!(built.len(), 5);
    assert_eq!(built[0].color, ShapeColor::Engine);
    assert_eq!(built[1].color, ShapeColor::Blue);
    assert_eq!(built[2].color, ShapeColor::Yellow);
    assert_eq!(built[3].color, ShapeColor::Red);
    assert_eq!(built[4].color, ShapeColor::Green);
    assert_eq!(built[0].opacity, 0.9);
    assert_eq!(built[1].opacity, 0.55);
}

#[test]
fn arrows_use_width_from_win_chance_loss() {
    let arrows = vec![
        arrow(0, true, 0.0, Square::E4),
        arrow(1, false, 1.0, Square::D4),
        arrow(2, false, 5.0, Square::C4),
        arrow(3, false, 10.0, Square::B4),
    ];
    let built = build_board_arrows(&arrows);
    assert!(built[0].width > built[1].width);
    assert!(built[1].width > built[2].width);
    assert!(built[3].width >= 0.07);
    assert_eq!(arrow_width(&arrow(0, true, f64::NAN, Square::E4)), 0.22);
    assert_eq!(arrow_width(&arrow(0, false, -5.0, Square::E4)), 0.16);
}

#[test]
fn empty_snapshot_has_no_top_score_and_none_engine_is_skipped() {
    let start = start();
    let off = off_engine(&start);
    let snapshot = AnalysisSnapshot {
        position: start,
        engines: vec![off],
    };
    assert_eq!(top_score(&snapshot), None);
}

#[test]
fn line_tokens_number_san_and_stop_at_illegal_moves() {
    let start = start();
    let moves = pv(&start, &["e2e4", "e7e5", "g1f3"]);
    let tokens = super::format_score::build_line_tokens(&start, &moves);
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[0].label, "1. e4");
    assert_eq!(tokens[1].label, "e5");
    assert_eq!(tokens[2].label, "2. Nf3");
    assert_eq!(tokens[2].moves.len(), 3);
    let black = pv(&start, &["e2e4", "e7e5"]);
    let after_e4 = start.clone().play(black[0]).expect("e4");
    let tokens = super::format_score::build_line_tokens(&after_e4, &black[1..]);
    assert_eq!(tokens[0].label, "1... e5");
    let repeated = super::format_score::build_line_tokens(&start, &[moves[0], moves[0]]);
    assert_eq!(repeated.len(), 1);
}

#[gpui::test]
async fn long_captions_stay_on_one_line(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![waiting_engine(&start, "Any")],
    };
    let (_fixture, visual) = open(cx, snapshot);
    let mut heights = [Language::English, Language::German].map(|language| {
        visual.update(|window, cx| {
            // The largest font leaves the least room.
            let settings = ThemeSettings {
                base_font_size: 20.0,
                ..ThemeSettings::default()
            };
            apply_theme(cx, settings, false);
            language.apply(cx);
            window.refresh();
        });
        visual.run_until_parked();
        let speed = visual.debug_bounds("analysis-stat-84").expect("speed");
        speed.size.height
    });
    heights.sort_by(|a, b| a.partial_cmp(b).expect("heights"));
    assert_eq!(heights[0], heights[1]);
}

#[gpui::test]
async fn resting_on_a_move_of_a_line_shows_where_it_leads(cx: &mut TestAppContext) {
    let start = start();
    let snapshot = AnalysisSnapshot {
        position: start.clone(),
        engines: vec![ready_engine(&start)],
    };
    let (fixture, visual) = open(cx, snapshot);
    let mut e4 = Vec::new();
    for orientation in [Orientation::WhiteBottom, Orientation::BlackBottom] {
        fixture.view.update(visual, |view, cx| {
            view.set_orientation(orientation);
            cx.notify();
        });
        visual.simulate_mouse_move(gpui::point(px(1.0), px(1.0)), None, Modifiers::none());
        visual.run_until_parked();
        let token = visual
            .debug_bounds("analysis-token-Stockfish 17.1-0-1")
            .expect("the second move");
        assert!(visual.debug_bounds("analysis-preview").is_none());
        visual.simulate_mouse_move(token.center(), None, Modifiers::none());
        visual.executor().advance_clock(Duration::from_millis(600));
        visual.run_until_parked();
        assert!(visual.debug_bounds("analysis-preview").is_some());
        for gone in ["e2", "e7"] {
            let id = leak(format!("analysis-preview-board-piece-{gone}"));
            assert!(visual.debug_bounds(id).is_none(), "{gone}");
        }
        let mut place = |square: &str| {
            let id = leak(format!("analysis-preview-board-piece-{square}"));
            visual.debug_bounds(id).expect("a pawn").origin.y
        };
        e4.push(place("e4") > place("e5"));
    }
    assert_eq!(e4, [true, false]);
}

impl AnalysisView {
    pub(crate) fn line_focused(&self, window: &gpui::Window, cx: &gpui::App) -> bool {
        self.line_focus
            .values()
            .any(|handle| handle.contains_focused(window, cx))
    }
}

#[gpui::test]
async fn expected_results_are_shown_when_the_engine_tells_them(cx: &mut TestAppContext) {
    let start = start();
    let (fixture, visual) = open(
        cx,
        AnalysisSnapshot {
            position: start.clone(),
            engines: vec![ready_engine(&start)],
        },
    );
    assert!(visual.debug_bounds("analysis-stat-72").is_none());
    let mut lines = ready_engine(&start).lines.lines().to_vec();
    lines[0].wdl = Some(kingfisher_domain::position_score::Wdl {
        win: 404,
        draw: 350,
        loss: 246,
    });
    let engine = EngineAnalysis {
        lines: ShownLines::Ready {
            position: start.clone(),
            lines,
        },
        ..ready_engine(&start)
    };
    visual.executor().advance_clock(UPDATE_INTERVAL);
    fixture.view.update(visual, |view, cx| {
        let next = AnalysisSnapshot {
            position: start,
            engines: vec![engine],
        };
        view.receive_snapshot(next, cx);
    });
    visual.executor().advance_clock(UPDATE_INTERVAL);
    visual.run_until_parked();
    let tree = a11y(visual);
    assert_tree_contains(
        &tree,
        &["\"label\": \"White wins 40%, draw 35%, White loses 25%\""],
    );
    assert!(visual.debug_bounds("analysis-stat-72").is_some());
}
