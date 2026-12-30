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
    CardView, Color, CoverageGap, CoverageReport, DifficultLine, Hint, HintLevel, PositionKey,
    PracticeAction, PracticeError, PracticeFeedback, PracticeNotice, PracticeResult,
    PracticeSaveState, PracticeScreen, PracticeStats, PracticeTraining, PracticeViewState,
    SessionMode, SessionTotals,
};
use shakmaty::{Chess, Move, Position, Role as PieceRole, Square};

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

#[gpui::test]
async fn overview_shows_stats_lists_controls_opens_lines_and_emits_actions(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, overview_with_lists());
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
        "e4 e5 Nf3 — mistakes 2, lapses 1, difficulty 6.5",
        "d4 d5 — 1,234 games",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Practice).key, "P");
    assert!(command(&commands, CommandId::Practice).enabled);
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);

    click_debug(visual, "practice-difficult-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PracticeOpeningsEvent::OpenLine {
            line: vec!["e4".to_owned(), "e5".to_owned(), "Nf3".to_owned()],
            color: Color::White,
        }]
    );
    fixture.events.borrow_mut().clear();
    click_debug(visual, "practice-gap-0");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PracticeOpeningsEvent::OpenLine {
            line: vec!["d4".to_owned(), "d5".to_owned()],
            color: Color::White,
        }]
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
async fn training_shows_context_turn_hints_commands_and_board_marks(cx: &mut TestAppContext) {
    let position = after_moves(&["e4", "e5"]);
    let mut state = training_state(Some(card(
        position,
        &["e4", "e5"],
        Some((Square::E7, Square::E5)),
    )));
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Piece {
        roles: vec![PieceRole::Pawn],
    });
    training.hint_level = Some(HintLevel::One);
    training.totals.hint_level = Some(HintLevel::One);
    let (fixture, visual) = open(cx, state);
    draw(visual);
    assert!(visual.debug_bounds("practice-training").is_some());
    assert!(visual.debug_bounds("practice-board-column").is_some());
    assert!(visual.debug_bounds("practice-totals").is_some());
    let board = board_state(&fixture, visual);
    assert_eq!(board.last_move, Some((Square::E7, Square::E5)));
    assert_eq!(board.position.turn(), Color::White);
    let tree = a11y(visual);
    for expected in [
        "\"label\": \"Opening practice\"",
        "\"label\": \"Line: 1. e4 e5\"",
        "\"label\": \"White to move. Make your move on the board.\"",
        "Hint 1 of 3. Move a piece: pawn",
        "\"label\": \"Correct: 5\"",
        "\"label\": \"Wrong: 1\"",
        "\"label\": \"Streak: 2\"",
        "\"label\": \"Best streak: 4\"",
        "\"label\": \"Remaining: 8\"",
        "\"label\": \"Hint\"",
        "\"label\": \"Show answer\"",
        "\"label\": \"Overview\"",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::RevealHint).enabled);
    assert!(command(&commands, CommandId::ShowAnswer).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);
    assert!(command(&commands, CommandId::BackToOverview).enabled);

    fixture.actions.borrow_mut().clear();
    right_circle(visual, BoardOrientation::WhiteBottom, "a1");
    assert!(actions(&fixture).is_empty());
    click_debug(visual, "practice-button-RevealHint");
    assert_eq!(last_action(&fixture), Some(PracticeAction::RevealHint));
    click_debug(visual, "practice-button-ShowAnswer");
    assert_eq!(last_action(&fixture), Some(PracticeAction::ShowAnswer));
    click_debug(visual, "practice-button-BackToOverview");
    assert_eq!(last_action(&fixture), Some(PracticeAction::BackToOverview));

    let mut state = fixture.state.borrow().clone().expect("state");
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Squares {
        from: vec![Square::E2],
        to: vec![Square::E4],
    });
    training.hint_level = Some(HintLevel::Two);
    set_state(&fixture, visual, Some(state));
    assert!(a11y(visual).contains("Move from e2 to e4"));
    let board = board_state(&fixture, visual);
    assert_eq!(board.circles.len(), 2);
    assert_eq!(board.circles[0].square, Square::E2);
    assert_eq!(board.circles[1].square, Square::E4);

    let mut state = fixture.state.borrow().clone().expect("state");
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Answer {
        moves: vec![kingfisher_app::practice_openings::ExpectedMove {
            chess_move: parse_move(&after_moves(&["e4", "e5"]), "Nf3"),
            san: "Nf3".to_owned(),
        }],
    });
    training.hint_level = Some(HintLevel::Three);
    set_state(&fixture, visual, Some(state));
    let tree = a11y(visual);
    assert!(tree.contains("Hint 3 of 3"), "{tree}");
    assert!(tree.contains("Answer: Nf3"), "{tree}");
    assert!(board_state(&fixture, visual).circles.is_empty());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
}

#[gpui::test]
async fn board_move_emits_answer_and_is_blocked_with_feedback(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::Answer(parse_move(&Chess::default(), "e4")))
    );

    let mut correct = fixture.state.borrow().clone().expect("state");
    training_mut(&mut correct).feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: None,
    });
    set_state(&fixture, visual, Some(correct));
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(tree.contains("Next"), "{tree}");
    assert!(board_state(&fixture, visual).read_only);
    assert!(visual.debug_bounds("practice-feedback").is_some());
    fixture.actions.borrow_mut().clear();
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert!(actions(&fixture).is_empty());
    click_debug(visual, "practice-button-Next");
    assert_eq!(last_action(&fixture), Some(PracticeAction::Next));
}

#[gpui::test]
async fn wrong_feedback_offers_show_answer_without_leaking_and_reveals_on_request(
    cx: &mut TestAppContext,
) {
    let position = after_moves(&["e4", "e5"]);
    let mut state = training_state(Some(card(
        position,
        &["e4", "e5"],
        Some((Square::E7, Square::E5)),
    )));
    let training = training_mut(&mut state);
    training.feedback = Some(PracticeFeedback::Wrong {
        played: Some("d4".to_owned()),
        answer: None,
    });
    training.totals.wrong = 2;
    training.totals.correct = 5;
    let (fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Wrong move: d4."), "{tree}");
    assert!(
        tree.contains("The card will be asked again later."),
        "{tree}"
    );
    assert!(tree.contains("\"label\": \"Show answer\""), "{tree}");
    assert!(
        !tree.contains("Nf3"),
        "wrong feedback leaked solution: {tree}"
    );
    assert!(visual.debug_bounds("practice-hint").is_none());
    assert!(board_state(&fixture, visual).read_only);
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
    click_debug(visual, "practice-button-ShowAnswer");
    assert_eq!(last_action(&fixture), Some(PracticeAction::ShowAnswer));
    click_debug(visual, "practice-button-Next");
    assert_eq!(last_action(&fixture), Some(PracticeAction::Next));
    let next_width = visual
        .debug_bounds("practice-button-Next")
        .expect("next button")
        .size
        .width;
    assert!(
        f32::from(next_width) < 220.0,
        "next button stretched: {next_width:?}"
    );
    fixture.actions.borrow_mut().clear();
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert!(actions(&fixture).is_empty());

    let mut answered = fixture.state.borrow().clone().expect("state");
    training_mut(&mut answered).feedback = Some(PracticeFeedback::Wrong {
        played: Some("d4".to_owned()),
        answer: Some(vec!["Nf3".to_owned()]),
    });
    set_state(&fixture, visual, Some(answered));
    let tree = a11y(visual);
    assert!(tree.contains("Wrong move: d4."), "{tree}");
    assert!(tree.contains("Answer: Nf3."), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
}

#[gpui::test]
async fn show_answer_before_answering_and_saving_statuses(cx: &mut TestAppContext) {
    let mut state = training_state(Some(card(Chess::default(), &[], None)));
    training_mut(&mut state).feedback = Some(PracticeFeedback::AnswerShown {
        moves: vec!["e4".to_owned()],
    });
    state.save = PracticeSaveState::Saving;
    let (fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Answer: e4."), "{tree}");
    assert!(
        tree.contains("The card will be asked again later."),
        "{tree}"
    );
    assert!(tree.contains("Saving progress…"), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::Next).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);

    let mut saved = fixture.state.borrow().clone().expect("state");
    saved.save = PracticeSaveState::Saved;
    set_state(&fixture, visual, Some(saved));
    assert!(visual.debug_bounds("practice-save-status").is_some());
    assert!(a11y(visual).contains("Progress saved."));

    let mut failed = fixture.state.borrow().clone().expect("state");
    failed.save = PracticeSaveState::Failed(Arc::new(PracticeError::Write {
        path: PathBuf::from("/data/progress.json"),
        source: io::Error::new(io::ErrorKind::PermissionDenied, "read-only"),
    }));
    set_state(&fixture, visual, Some(failed));
    let tree = a11y(visual);
    assert!(
        tree.contains("Could not write progress to /data/progress.json"),
        "{tree}"
    );
    assert!(
        tree.contains("Check the progress file and retry."),
        "{tree}"
    );
    assert!(visual.debug_bounds("practice-save-error").is_some());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::RetrySave).enabled);
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "practice-button-RetrySave");
    assert_eq!(last_action(&fixture), Some(PracticeAction::RetrySave));
    let retry_width = visual
        .debug_bounds("practice-button-RetrySave")
        .expect("retry button")
        .size
        .width;
    assert!(
        f32::from(retry_width) < 220.0,
        "retry button stretched: {retry_width:?}"
    );
}

#[gpui::test]
async fn action_error_and_notices_show_messages_and_dismiss_clears_error(cx: &mut TestAppContext) {
    let mut state = overview_with_lists();
    state.notice = Some(PracticeNotice::UnreadableFile {
        path: PathBuf::from("/data/repertoire.progress.json"),
        backup: PathBuf::from("/data/repertoire.progress.json.bak"),
    });
    let (fixture, visual) = open(cx, state);
    *fixture.fail.borrow_mut() = Some(PracticeError::NoCurrentCard);
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains(
            "The progress file /data/repertoire.progress.json could not be read; a backup was kept at /data/repertoire.progress.json.bak."
        ),
        "{tree}"
    );
    assert!(
        tree.contains("Practice starts from fresh progress."),
        "{tree}"
    );
    click_debug(visual, "practice-button-Practice");
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("No card is waiting for an answer."), "{tree}");
    assert!(tree.contains("Start a new session."), "{tree}");
    assert!(visual.debug_bounds("practice-action-error").is_some());
    click_debug(visual, "practice-action-error-dismiss");
    draw(visual);
    assert!(visual.debug_bounds("practice-action-error").is_none());

    let mut newer = fixture.state.borrow().clone().expect("state");
    newer.notice = Some(PracticeNotice::NewerVersion {
        path: PathBuf::from("/data/new.progress.json"),
        version: 7,
    });
    set_state(&fixture, visual, Some(newer));
    let tree = a11y(visual);
    assert!(
        tree.contains("was written by a newer version (7) and stays untouched."),
        "{tree}"
    );
    assert!(
        tree.contains("Update Kingfisher to use it; practice can continue without saving."),
        "{tree}"
    );
}

#[gpui::test]
async fn training_without_card_black_orientation_and_zero_hint_level(cx: &mut TestAppContext) {
    let e4 = after_moves(&["e4"]);
    let mut black = training_state(Some(card(e4, &["e4"], Some((Square::E2, Square::E4)))));
    black.color = Color::Black;
    training_mut(&mut black).hint = Some(Hint::Piece {
        roles: vec![PieceRole::Knight],
    });
    let (fixture, visual) = open(cx, black);
    draw(visual);
    assert_eq!(
        board_state(&fixture, visual).orientation,
        BoardOrientation::BlackBottom
    );
    let tree = a11y(visual);
    assert!(tree.contains("Line: 1. e4"), "{tree}");
    assert!(
        tree.contains("Black to move. Make your move on the board."),
        "{tree}"
    );
    assert!(tree.contains("Hint 0 of 3"), "{tree}");
    assert!(tree.contains("Move a piece: knight"), "{tree}");

    let empty = training_state(None);
    set_state(&fixture, visual, Some(empty));
    draw(visual);
    assert!(visual.debug_bounds("practice-training-empty").is_some());
    assert!(a11y(visual).contains("No cards are waiting to be practised."));
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);
}

#[gpui::test]
async fn board_size_follows_view_bounds_not_the_window(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(420.0), px(700.0)));
    settle(visual);
    let side = board_state(&fixture, visual).side;
    assert!(side < 340.0, "board did not follow 420-wide view: {side}");
    assert!(side > 200.0, "board collapsed at 420-wide view: {side}");
    visual.simulate_resize(size(px(340.0), px(500.0)));
    settle(visual);
    let side = board_state(&fixture, visual).side;
    assert!(side < 250.0, "board did not follow 340-wide view: {side}");
    assert!(side > 160.0, "board collapsed at 340-wide view: {side}");
    draw(visual);
    let view = visual
        .debug_bounds("practice-openings-view")
        .expect("view bounds");
    let board = visual.debug_bounds("enter-move-hit").expect("board bounds");
    assert!(board.origin.x >= view.origin.x);
    assert!(board.origin.x + board.size.width <= view.origin.x + view.size.width);
}

#[gpui::test]
async fn keyboard_focus_and_enter_activate_training_actions(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    fixture.actions.borrow_mut().clear();
    for _ in 0..10 {
        visual.update(|window, cx| window.focus_next(cx));
        settle(visual);
        visual.simulate_keystrokes("enter");
        settle(visual);
        if !actions(&fixture).is_empty() {
            break;
        }
    }
    let performed = actions(&fixture);
    assert!(
        performed.contains(&PracticeAction::RevealHint)
            || performed.contains(&PracticeAction::ShowAnswer)
            || performed.contains(&PracticeAction::BackToOverview),
        "{performed:?}"
    );
}

#[gpui::test]
async fn command_table_and_defensive_rows_cover_unavailable_states(cx: &mut TestAppContext) {
    review_style(cx);
    let none = build_commands(None, Language::English);
    assert!(none.iter().all(|command| !command.enabled));
    let (fixture, visual) = open(cx, overview_with_lists());
    draw(visual);
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Practice).key, "P");
    assert!(!command(&commands, CommandId::RetrySave).enabled);
    assert!(!command(&commands, CommandId::BackToOverview).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    let mut state = training_state(Some(card(Chess::default(), &[], None)));
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Answer { moves: Vec::new() });
    training.hint_level = Some(HintLevel::Three);
    training.feedback = Some(PracticeFeedback::Wrong {
        played: None,
        answer: None,
    });
    let commands = build_commands(Some(&state), Language::English);
    assert!(command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
    assert!(!command(&commands, CommandId::BackToOverview).enabled);

    fixture.view.update(visual, |view, cx| {
        drop(view.render_difficult_row(999, cx));
        drop(view.render_gap_row(999, cx));
        view.state = None;
        drop(view.render_difficult_row(0, cx));
        drop(view.render_gap_row(0, cx));
    });
}

fn result_state() -> PracticeViewState {
    let mut state = overview_with_lists();
    state.save = PracticeSaveState::Saved;
    let stats = Arc::clone(&state.stats);
    state.screen = PracticeScreen::Result(PracticeResult {
        totals: SessionTotals {
            correct: 12,
            wrong: 2,
            streak: 4,
            best_streak: 6,
            remaining: 0,
            hint_level: None,
        },
        stats,
    });
    state
}

#[gpui::test]
async fn loading_screen_and_open_failure_are_visible_and_loading_has_no_actions(
    cx: &mut TestAppContext,
) {
    let mut loading = overview_with_lists();
    loading.screen = PracticeScreen::Loading(Color::Black);
    let (fixture, visual) = open(cx, loading);
    draw(visual);
    assert!(visual.debug_bounds("practice-loading").is_some());
    assert!(a11y(visual).contains("Loading Black repertoire…"));
    let mut loading_white = overview_with_lists();
    loading_white.screen = PracticeScreen::Loading(Color::White);
    set_state(&fixture, visual, Some(loading_white));
    draw(visual);
    assert!(a11y(visual).contains("Loading White repertoire…"));
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(commands.iter().all(|command| !command.enabled));

    let mut failed = overview_with_lists();
    failed.open_error = Some(Arc::new(PracticeError::Read {
        path: PathBuf::from("/data/repertoire.pgn"),
        source: io::Error::new(io::ErrorKind::NotFound, "missing"),
    }));
    set_state(&fixture, visual, Some(failed));
    draw(visual);
    assert!(visual.debug_bounds("practice-open-error").is_some());
    let tree = a11y(visual);
    assert!(
        tree.contains("Could not read progress from /data/repertoire.pgn: missing"),
        "{tree}"
    );
    assert!(tree.contains("Reload the repertoire."), "{tree}");
}

#[gpui::test]
async fn result_screen_shows_summary_actions_and_list_counts_follow_state(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, result_state());
    draw(visual);
    for id in [
        "practice-result",
        "practice-save-status",
        "practice-button-Practice",
        "practice-button-BackToOverview",
    ] {
        assert!(visual.debug_bounds(id).is_some(), "missing {id}");
    }
    let tree = a11y(visual);
    for expected in [
        "Session complete",
        "You finished all cards in this session. Progress is saved in the background.",
        "Correct: 12",
        "Wrong: 2",
        "Streak: 4",
        "Best streak: 6",
        "Remaining: 0",
        "Progress saved.",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    click_debug(visual, "practice-button-Practice");
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
    click_debug(visual, "practice-button-BackToOverview");
    assert_eq!(last_action(&fixture), Some(PracticeAction::BackToOverview));

    set_state(&fixture, visual, Some(overview_without_lists()));
    draw(visual);
    assert!(a11y(visual).contains("No difficult lines yet."));
    assert!(visual.debug_bounds("practice-difficult-0").is_none());
    assert!(visual.debug_bounds("practice-gap-0").is_none());
    set_state(&fixture, visual, Some(overview_with_lists()));
    draw(visual);
    assert!(a11y(visual).contains("club-repertoire.pgn · White"));
    assert!(visual.debug_bounds("practice-difficult-0").is_some());
    assert!(visual.debug_bounds("practice-gap-0").is_some());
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
async fn training_shows_full_line_opponent_reply_and_ignores_shape_intent(cx: &mut TestAppContext) {
    let position = after_moves(&["e4", "e5", "Nf3"]);
    let mut state = training_state(Some(card(
        position,
        &["e4", "e5", "Nf3"],
        Some((Square::G1, Square::F3)),
    )));
    let (fixture, visual) = open(cx, state.clone());
    draw(visual);
    assert!(a11y(visual).contains("Line: 1. e4 e5 2. Nf3"));

    let training = training_mut(&mut state);
    training.feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: Some("e5".to_owned()),
    });
    set_state(&fixture, visual, Some(state));
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(tree.contains("Opponent played e5."), "{tree}");

    fixture.actions.borrow_mut().clear();
    visual.update(|window, cx| {
        let weak = fixture.view.downgrade();
        super::request_board_intent(
            &weak,
            &Intent::DrawCircle {
                square: Square::E4,
                color: ShapeColor::Yellow,
            },
            window,
            cx,
        );
    });
    settle(visual);
    assert!(actions(&fixture).is_empty());
}

#[gpui::test]
async fn correct_feedback_does_not_show_the_repeat_note(cx: &mut TestAppContext) {
    let mut state = training_state(Some(card(Chess::default(), &[], None)));
    training_mut(&mut state).feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: None,
    });
    let (_fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(
        !tree.contains("The card will be asked again later."),
        "correct feedback leaked repeat note: {tree}"
    );
}

#[test]
fn update_bounds_reports_only_real_size_changes() {
    let slot = Rc::new(RefCell::new(None));
    let small = Bounds::new(point(px(0.0), px(0.0)), size(px(400.0), px(700.0)));
    let moved = Bounds::new(point(px(20.0), px(10.0)), size(px(400.0), px(700.0)));
    let larger = Bounds::new(point(px(0.0), px(0.0)), size(px(420.0), px(700.0)));
    assert!(super::render_layout::update_bounds(&slot, small));
    assert!(!super::render_layout::update_bounds(&slot, small));
    assert!(!super::render_layout::update_bounds(&slot, moved));
    assert!(super::render_layout::update_bounds(&slot, larger));
}

#[gpui::test]
async fn bounds_probe_refreshes_the_view_after_the_first_paint(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(420.0), px(700.0)));
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
    assert!((board_state(&fixture, visual).side - 315.0).abs() < 0.01);
}

#[gpui::test]
async fn board_sizes_exactly_from_view_bounds_and_refresh_after_probe(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    for (width, height, expected) in [
        (420.0, 700.0, 315.0),
        (340.0, 500.0, 225.0),
        (900.0, 700.0, 572.0),
        (700.0, 700.0, 372.0),
    ] {
        visual.simulate_resize(size(px(width), px(height)));
        settle(visual);
        let side = board_state(&fixture, visual).side;
        assert!(
            (side - expected).abs() < 0.01,
            "at {width}x{height}: {side} != {expected}"
        );
    }
    visual.simulate_resize(size(px(420.0), px(700.0)));
    settle(visual);
    draw(visual);
    let bounds = visual
        .debug_bounds("practice-board-column")
        .expect("board column");
    let probe = visual.debug_bounds("practice-openings-view").expect("view");
    assert!(bounds.origin.x >= probe.origin.x);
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
    assert!((f32::from(list_box.size.height) - 4.0 * 48.0).abs() < 0.1);
    let gap_box = visual
        .debug_bounds("practice-gap-list-box")
        .expect("gap list box");
    assert!((f32::from(gap_box.size.height) - 4.0 * 48.0).abs() < 0.1);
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
    assert!((f32::from(list_box.size.height) - 3.0 * 48.0).abs() < 0.1);
    let gap_box = visual
        .debug_bounds("practice-gap-list-box")
        .expect("gap list box");
    assert!((f32::from(gap_box.size.height) - 3.0 * 48.0).abs() < 0.1);
}

#[gpui::test]
async fn training_layout_switches_at_the_exact_width_boundary(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (_fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(700.0), px(700.0)));
    settle(visual);
    draw(visual);
    let board = visual
        .debug_bounds("practice-board-column")
        .expect("board column");
    let panel = visual
        .debug_bounds("practice-training-panel")
        .expect("panel");
    assert_eq!(board.origin.y, panel.origin.y);
    assert!(panel.origin.x > board.origin.x);
    visual.simulate_resize(size(px(699.0), px(700.0)));
    settle(visual);
    draw(visual);
    let board = visual
        .debug_bounds("practice-board-column")
        .expect("board column");
    let panel = visual
        .debug_bounds("practice-training-panel")
        .expect("panel");
    assert!(panel.origin.y > board.origin.y);
}

#[test]
fn every_practice_error_and_notice_has_a_message_and_next_step() {
    let errors = vec![
        (
            PracticeError::Read {
                path: PathBuf::from("/r.pgn"),
                source: io::Error::new(io::ErrorKind::NotFound, "missing"),
            },
            "Could not read progress from /r.pgn: missing",
            "Reload the repertoire.",
        ),
        (
            PracticeError::Write {
                path: PathBuf::from("/w.json"),
                source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
            },
            "Could not write progress to /w.json: denied",
            "Check the progress file and retry.",
        ),
        (
            PracticeError::ReadOnly(PathBuf::from("/ro.json")),
            "The progress file is read-only: /ro.json",
            "Make the progress file writable and retry.",
        ),
        (
            PracticeError::Backup {
                path: PathBuf::from("/b.json"),
                source: io::Error::other("disk full"),
            },
            "Could not keep a copy of /b.json: disk full",
            "Check the profile folder and retry.",
        ),
        (
            PracticeError::Encode(
                serde_json::from_str::<u8>("not json").expect_err("invalid json"),
            ),
            "The progress could not be encoded.",
            "Check the progress file and retry.",
        ),
        (
            PracticeError::NoCurrentCard,
            "No card is waiting for an answer.",
            "Start a new session.",
        ),
        (
            PracticeError::UnknownCard,
            "The card is not in the stored progress.",
            "Start a new session.",
        ),
    ];
    for (error, message, action) in errors {
        let problem = practice_error_problem(Language::English, &error);
        assert_eq!(problem.message, message);
        assert_eq!(problem.action, action);
        let german = practice_error_problem(Language::German, &error);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
    let notices = vec![
        (
            PracticeNotice::UnreadableFile {
                path: PathBuf::from("/old.json"),
                backup: PathBuf::from("/old.json.bak"),
            },
            "The progress file /old.json could not be read; a backup was kept at /old.json.bak.",
            "Practice starts from fresh progress.",
        ),
        (
            PracticeNotice::NewerVersion {
                path: PathBuf::from("/new.json"),
                version: 9,
            },
            "The progress file /new.json was written by a newer version (9) and stays untouched.",
            "Update Kingfisher to use it; practice can continue without saving.",
        ),
    ];
    for (notice, message, action) in notices {
        let problem = notice_problem(Language::English, &notice);
        assert_eq!(problem.message, message);
        assert_eq!(problem.action, action);
        let german = notice_problem(Language::German, &notice);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
}

#[test]
fn hint_text_and_piece_names_cover_every_role_and_hint_shape() {
    let language = Language::English;
    assert_eq!(role_name(language, PieceRole::Pawn), "pawn");
    assert_eq!(role_name(language, PieceRole::Knight), "knight");
    assert_eq!(role_name(language, PieceRole::Bishop), "bishop");
    assert_eq!(role_name(language, PieceRole::Rook), "rook");
    assert_eq!(role_name(language, PieceRole::Queen), "queen");
    assert_eq!(role_name(language, PieceRole::King), "king");
    assert_eq!(role_name(Language::German, PieceRole::Knight), "Springer");
    assert_eq!(
        translate(Language::English, "practice.result.title"),
        "Session complete"
    );
    let _ = crate::translate_text::format_number(Language::English, 6.5, 1);
}
