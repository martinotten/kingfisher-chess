#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "practice view tests walk complete screens, board input and full error tables"
)]
use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Bounds, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size,
};
use kingfisher_app::practice_openings::{
    CardView, CoverageGap, CoverageReport, DifficultLine, GameComparison, Hint, HintLevel,
    PositionKey, PracticeAction, PracticeError, PracticeFeedback, PracticeNotice, PracticeResult,
    PracticeSaveState, PracticeScreen, PracticeStats, PracticeTraining, PracticeViewState,
    SessionMode, SessionTotals,
};
use shakmaty::{Chess, Color, Move, Position, Role as PieceRole, Square};

use super::BoardState;
use super::build_commands::{CommandId, build_commands};
use super::render_feedback::role_name;
use super::translate_errors::{notice_problem, practice_error_problem};
use super::{Command, Intent, PracticeAccess, PracticeOpeningsEvent, PracticeOpeningsView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation, ShapeColor};
use crate::translate_text::{Language, translate};

struct Fixture {
    view: gpui::Entity<PracticeOpeningsView>,
    state: Rc<RefCell<Option<PracticeViewState>>>,
    actions: Rc<RefCell<Vec<PracticeAction>>>,
    events: Rc<RefCell<Vec<PracticeOpeningsEvent>>>,
    gone: Rc<Cell<bool>>,
    fail: Rc<RefCell<Option<PracticeError>>>,
}

fn review_style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
}

fn open(cx: &mut TestAppContext, initial: PracticeViewState) -> (Fixture, &mut VisualTestContext) {
    review_style(cx);
    let state = Rc::new(RefCell::new(Some(initial)));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let gone = Rc::new(Cell::new(false));
    let fail = Rc::new(RefCell::new(None));
    let reader = Rc::clone(&state);
    let gone_read = Rc::clone(&gone);
    let writer = Rc::clone(&state);
    let action_log = Rc::clone(&actions);
    let error_slot = Rc::clone(&fail);
    let access = PracticeAccess::new(
        move |_| {
            (!gone_read.get())
                .then(|| reader.borrow().clone())
                .flatten()
        },
        move |_, action| {
            action_log.borrow_mut().push(*action);
            if let Some(error) = error_slot.borrow_mut().take() {
                return Err(error);
            }
            Ok(writer.borrow().clone())
        },
    );
    let events_handle = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = PracticeOpeningsView::new(access, cx);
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
            actions,
            events,
            gone,
            fail,
        },
        visual,
    )
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
}

fn settle(visual: &mut VisualTestContext) {
    for _ in 0..4 {
        visual.run_until_parked();
        draw(visual);
    }
}

fn click_debug(visual: &mut VisualTestContext, id: &'static str) {
    draw(visual);
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
    settle(visual);
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn refresh(fixture: &Fixture, visual: &mut VisualTestContext) {
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    settle(visual);
}

fn set_state(fixture: &Fixture, visual: &mut VisualTestContext, state: Option<PracticeViewState>) {
    *fixture.state.borrow_mut() = state;
    refresh(fixture, visual);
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

fn board_state(fixture: &Fixture, visual: &mut VisualTestContext) -> BoardState {
    fixture
        .view
        .read_with(visual, |view, cx| view.board.read(cx).state())
}

fn actions(fixture: &Fixture) -> Vec<PracticeAction> {
    fixture.actions.borrow().clone()
}

fn last_action(fixture: &Fixture) -> Option<PracticeAction> {
    fixture.actions.borrow().last().copied()
}

fn key() -> PositionKey {
    PositionKey::of(&Chess::default())
}

fn overview_with_lists() -> PracticeViewState {
    PracticeViewState {
        repertoire_name: "club-repertoire.pgn".to_owned(),
        color: Color::White,
        mode: SessionMode::SinglePositions,
        stats: Arc::new(PracticeStats {
            total: 12,
            due_today: 3,
            learned: 7,
            new_available: 2,
            next_due: None,
            difficult_lines: vec![DifficultLine {
                card: key(),
                line: vec!["e4".to_owned(), "e5".to_owned(), "Nf3".to_owned()],
                mistakes: 2,
                lapses: 1,
                difficulty: 6.5,
            }],
        }),
        gaps: Arc::new(CoverageReport {
            gaps: vec![CoverageGap {
                line: vec!["d4".to_owned(), "d5".to_owned()],
                opponent_move: "d5".to_owned(),
                position: key(),
                games: Some(1_234),
            }],
        }),
        comparison: GameComparison::None,
        next_due_in: None,
        auto_next: true,
        notice: None,
        save: PracticeSaveState::Idle,
        open_error: None,
        screen: PracticeScreen::Overview,
    }
}

fn overview_without_lists() -> PracticeViewState {
    let mut state = overview_with_lists();
    let stats = Arc::make_mut(&mut state.stats);
    stats.total = 0;
    stats.due_today = 0;
    stats.new_available = 0;
    stats.difficult_lines.clear();
    Arc::make_mut(&mut state.gaps).gaps.clear();
    state
}

fn card(position: Chess, line: &[&str], last_move: Option<(Square, Square)>) -> CardView {
    CardView {
        key: PositionKey::of(&position),
        position,
        line: line.iter().map(|item| (*item).to_owned()).collect(),
        last_move,
    }
}

fn training_state(card: Option<CardView>) -> PracticeViewState {
    let mut state = overview_with_lists();
    state.screen = PracticeScreen::Training(Box::new(PracticeTraining {
        card,
        totals: SessionTotals {
            correct: 5,
            wrong: 1,
            streak: 2,
            best_streak: 4,
            remaining: 8,
            hint_level: None,
        },
        hint: None,
        hint_level: None,
        feedback: None,
    }));
    state
}

fn training_mut(state: &mut PracticeViewState) -> &mut PracticeTraining {
    match &mut state.screen {
        PracticeScreen::Training(training) => training,
        PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => {
            panic!("not training")
        }
    }
}

fn parse_move(position: &Chess, san: &str) -> Move {
    let parsed: shakmaty::san::San = san.parse().expect("san");
    parsed.to_move(position).expect("legal move")
}

fn after_moves(sans: &[&str]) -> Chess {
    let mut position = Chess::default();
    for san in sans {
        let played = parse_move(&position, san);
        position = position.play(played).expect("apply move");
    }
    position
}

fn board_bounds(visual: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    draw(visual);
    visual
        .debug_bounds("enter-move-hit")
        .expect("the board has bounds")
}

fn background_of(visual: &mut VisualTestContext, id: &'static str) -> String {
    draw(visual);
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    let quads = visual.update(|window, _| window.painted_quads());
    let scale = visual.update(|window, _| window.scale_factor());
    let left = f32::from(bounds.origin.x) * scale;
    let top = f32::from(bounds.origin.y) * scale;
    let width = f32::from(bounds.size.width) * scale;
    let height = f32::from(bounds.size.height) * scale;
    let mut found: Option<String> = None;
    for quad in quads {
        let close = (quad.bounds.origin.x.as_f32() - left).abs() < 1.5
            && (quad.bounds.origin.y.as_f32() - top).abs() < 1.5
            && (quad.bounds.size.width.as_f32() - width).abs() < 1.5
            && (quad.bounds.size.height.as_f32() - height).abs() < 1.5;
        if close {
            found = Some(format!("{:?}", quad.background));
        }
    }
    found.unwrap_or_else(|| panic!("no quad for {id}"))
}

fn square_point(
    visual: &mut VisualTestContext,
    orientation: BoardOrientation,
    square: Square,
) -> gpui::Point<gpui::Pixels> {
    let bounds = board_bounds(visual);
    let side = f32::from(bounds.size.width);
    let geometry = BoardGeometry::new(side, orientation);
    let (x, y) = geometry
        .square_center(square)
        .unwrap_or((side / 2.0, side / 2.0));
    point(bounds.origin.x + px(x), bounds.origin.y + px(y))
}

fn click_square(visual: &mut VisualTestContext, orientation: BoardOrientation, name: &str) {
    let square: Square = name.parse().unwrap_or(Square::A1);
    let target = square_point(visual, orientation, square);
    visual.simulate_click(target, Modifiers::none());
}

fn play_squares(
    visual: &mut VisualTestContext,
    orientation: BoardOrientation,
    from: &str,
    to: &str,
) {
    click_square(visual, orientation, from);
    click_square(visual, orientation, to);
    settle(visual);
}

fn right_circle(visual: &mut VisualTestContext, orientation: BoardOrientation, name: &str) {
    let square: Square = name.parse().unwrap_or(Square::A1);
    let target = square_point(visual, orientation, square);
    visual.simulate_mouse_down(target, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(target, MouseButton::Right, Modifiers::none());
    settle(visual);
}

mod apply_actions;
mod choose_repertoire;
mod run_training;
mod show_overview;
