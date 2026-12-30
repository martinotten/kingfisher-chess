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

use gpui::{Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use kingfisher_app::practice_openings::{
    Color, CoverageGap, CoverageReport, DailyLimit, DifficultLine, Hint, HintLevel, PracticeError,
    PracticeNotice, PracticeSession, PracticeStats, PracticeTime, Repertoire, RepertoireProgress,
    SessionMode, SessionOptions, SessionTotals, Timestamp,
};
use shakmaty::{Chess, Move, Position, Role as PieceRole, Square};

use super::build_commands::{CommandId, build_commands};
use super::read_state::{
    PracticeAction, PracticeFeedback, PracticeResult, PracticeSaveState, PracticeScreen,
    PracticeTraining, PracticeViewState,
};
use super::render_training::role_name;
use super::translate_errors::{notice_problem, practice_error_problem};
use super::{Command, PracticeAccess, PracticeOpeningsEvent, PracticeOpeningsView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation};
use crate::enter_move::BoardState;
use crate::translate_text::{Language, format_number, translate};

const PGN: &str = "1. e4 e5 2. Nf3 Nc6 *";
const ONE_CARD: &str = "1. e4 *";

struct OwnerData {
    repertoire: Repertoire,
    progress: RepertoireProgress,
    time: PracticeTime,
    session: Option<PracticeSession>,
    state: PracticeViewState,
    actions: Vec<PracticeAction>,
    fail_update: Option<PracticeError>,
    skip_on_next: bool,
}

impl OwnerData {
    fn new(pgn: &str, color: Color) -> Self {
        let repertoire = Repertoire::from_pgn(pgn, color);
        let time = PracticeTime::utc(Timestamp(0));
        let mut progress = RepertoireProgress::new();
        progress.sync(repertoire.cards(), time);
        let stats = progress.stats(&repertoire, time, DailyLimit::default());
        let gaps = repertoire.coverage(None);
        Self {
            repertoire,
            progress,
            time,
            session: None,
            state: PracticeViewState {
                repertoire_name: "club-repertoire.pgn".to_owned(),
                color,
                mode: SessionMode::SinglePositions,
                stats,
                gaps,
                notice: None,
                save: PracticeSaveState::Idle,
                screen: PracticeScreen::Overview,
            },
            actions: Vec::new(),
            fail_update: None,
            skip_on_next: false,
        }
    }

    fn state(&self) -> PracticeViewState {
        self.state.clone()
    }

    fn apply(
        &mut self,
        action: PracticeAction,
    ) -> Result<Option<PracticeViewState>, PracticeError> {
        self.actions.push(action);
        if let Some(error) = self.fail_update.take() {
            return Err(error);
        }
        match action {
            PracticeAction::SetColor(color) => {
                self.state.color = color;
            }
            PracticeAction::SetMode(mode) => {
                self.state.mode = mode;
            }
            PracticeAction::StartSession => self.start_session(),
            PracticeAction::RevealHint => self.reveal_hint(),
            PracticeAction::ShowAnswer => self.show_answer(),
            PracticeAction::Answer(played) => self.answer(played)?,
            PracticeAction::Next => self.next(),
            PracticeAction::BackToOverview => self.back_to_overview(),
            PracticeAction::RetrySave => {
                self.state.save = PracticeSaveState::Saving;
            }
        }
        Ok(Some(self.state()))
    }

    fn start_session(&mut self) {
        let options = SessionOptions {
            mode: self.state.mode,
            ..SessionOptions::default()
        };
        let session = PracticeSession::start(
            self.repertoire.clone(),
            self.progress.clone(),
            options,
            self.time,
        );
        let card = session.current();
        let totals = session.totals();
        let stats = session.statistics(self.time);
        self.session = Some(session);
        self.skip_on_next = false;
        self.state.stats = stats.clone();
        self.state.screen = match card {
            Some(card) => PracticeScreen::Training(PracticeTraining {
                card: Some(card),
                totals,
                hint: None,
                hint_level: None,
                feedback: None,
            }),
            None => PracticeScreen::Result(PracticeResult { totals, stats }),
        };
    }

    fn reveal_hint(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let hint = session.next_hint();
        let level = session.hint_level();
        let totals = session.totals();
        if let PracticeScreen::Training(training) = &mut self.state.screen {
            training.hint = hint;
            training.hint_level = level;
            training.totals = totals;
        }
    }

    fn show_answer(&mut self) {
        let key = match &self.state.screen {
            PracticeScreen::Training(PracticeTraining {
                card: Some(card),
                feedback: None,
                ..
            }) => card.key.clone(),
            _ => return,
        };
        let moves = self
            .repertoire
            .expected_moves(&key)
            .into_iter()
            .map(|item| item.san)
            .collect();
        if let PracticeScreen::Training(training) = &mut self.state.screen {
            training.hint = None;
            training.hint_level = None;
            training.feedback = Some(PracticeFeedback::AnswerShown { moves });
        }
        self.skip_on_next = true;
    }

    fn answer(&mut self, played: Move) -> Result<(), PracticeError> {
        let session = self.session.as_mut().ok_or(PracticeError::NoCurrentCard)?;
        let card = session.current().ok_or(PracticeError::NoCurrentCard)?;
        let outcome = session.answer(&played, self.time)?;
        let totals = session.totals();
        let progress = session.progress().clone();
        let stats = session.statistics(self.time);
        let feedback = if outcome.correct {
            PracticeFeedback::Correct {
                played: outcome.played_san,
                opponent: outcome.opponent_move.as_ref().map(|item| item.san.clone()),
            }
        } else {
            PracticeFeedback::Wrong {
                played: outcome.played_san,
            }
        };
        let mut displayed = card;
        if let Ok(next) = displayed.position.clone().play(played) {
            displayed.position = next;
        }
        if let Some(reply) = &outcome.opponent_move
            && let Ok(next) = displayed.position.clone().play(reply.chess_move)
        {
            displayed.position = next;
        }
        self.progress = progress;
        self.state.stats = stats;
        self.state.save = PracticeSaveState::Saving;
        if let PracticeScreen::Training(training) = &mut self.state.screen {
            training.card = Some(displayed);
            training.totals = totals;
            training.hint = None;
            training.hint_level = None;
            training.feedback = Some(feedback);
        }
        self.skip_on_next = false;
        Ok(())
    }

    fn next(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let has_feedback = matches!(
            &self.state.screen,
            PracticeScreen::Training(training) if training.feedback.is_some()
        );
        if !has_feedback {
            return;
        }
        if self.skip_on_next {
            session.skip();
            self.skip_on_next = false;
            self.progress = session.progress().clone();
        }
        let card = session.current();
        let totals = session.totals();
        let stats = session.statistics(self.time);
        self.state.stats = stats.clone();
        self.state.screen = match card {
            Some(card) => PracticeScreen::Training(PracticeTraining {
                card: Some(card),
                totals,
                hint: None,
                hint_level: None,
                feedback: None,
            }),
            None => PracticeScreen::Result(PracticeResult { totals, stats }),
        };
    }

    fn back_to_overview(&mut self) {
        self.session = None;
        self.skip_on_next = false;
        self.state.screen = PracticeScreen::Overview;
    }

    fn set_save(&mut self, save: PracticeSaveState) {
        self.state.save = save;
    }

    fn fail_next(&mut self, error: PracticeError) {
        self.fail_update = Some(error);
    }
}

struct Fixture {
    view: gpui::Entity<PracticeOpeningsView>,
    owner: Rc<RefCell<OwnerData>>,
    events: Rc<RefCell<Vec<PracticeOpeningsEvent>>>,
    gone: Rc<Cell<bool>>,
}

fn review_style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
}

fn open(
    cx: &mut TestAppContext,
    owner: Rc<RefCell<OwnerData>>,
) -> (Fixture, &mut VisualTestContext) {
    review_style(cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let gone = Rc::new(Cell::new(false));
    let reader = Rc::clone(&owner);
    let gone_read = Rc::clone(&gone);
    let writer = Rc::clone(&owner);
    let access = PracticeAccess::new(
        move |_| (!gone_read.get()).then(|| reader.borrow().state()),
        move |_, action| writer.borrow_mut().apply(*action),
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
            owner,
            events,
            gone,
        },
        visual,
    )
}

fn owner(pgn: &str, color: Color) -> Rc<RefCell<OwnerData>> {
    Rc::new(RefCell::new(OwnerData::new(pgn, color)))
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

fn board_bounds(visual: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    draw(visual);
    visual
        .debug_bounds("enter-move-hit")
        .expect("the board has bounds")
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

fn board_state(fixture: &Fixture, visual: &mut VisualTestContext) -> BoardState {
    fixture
        .view
        .read_with(visual, |view, cx| view.board.read(cx).state())
}

fn last_action(fixture: &Fixture) -> Option<PracticeAction> {
    fixture.owner.borrow().actions.last().copied()
}

fn actions(fixture: &Fixture) -> Vec<PracticeAction> {
    fixture.owner.borrow().actions.clone()
}

fn key() -> kingfisher_app::practice_openings::PositionKey {
    kingfisher_app::practice_openings::PositionKey::of(&Chess::default())
}

fn overview_with_lists(owner: &Rc<RefCell<OwnerData>>) {
    let mut data = owner.borrow_mut();
    data.state.stats = PracticeStats {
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
    };
    data.state.gaps = CoverageReport {
        gaps: vec![CoverageGap {
            line: vec!["d4".to_owned(), "d5".to_owned()],
            opponent_move: "d5".to_owned(),
            position: key(),
            games: Some(1_234),
        }],
    };
}

#[gpui::test]
async fn overview_shows_stats_lists_controls_opens_lines_and_starts_practice(
    cx: &mut TestAppContext,
) {
    let owner = owner(PGN, Color::White);
    overview_with_lists(&owner);
    let (fixture, visual) = open(cx, owner);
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

    fixture.owner.borrow_mut().state.gaps.gaps.clear();
    refresh(&fixture, visual);
    draw(visual);
    assert!(a11y(visual).contains("No gaps found."));
    click_debug(visual, "practice-color-black");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::SetColor(Color::Black))
    );
    assert_eq!(fixture.owner.borrow().state.color, Color::Black);
    let tree = a11y(visual);
    assert!(tree.contains("club-repertoire.pgn · Black"), "{tree}");
    click_debug(visual, "practice-mode-whole");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::SetMode(SessionMode::WholeLines))
    );
    assert_eq!(fixture.owner.borrow().state.mode, SessionMode::WholeLines);
    click_debug(visual, "practice-button-Practice");
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
    draw(visual);
    assert!(visual.debug_bounds("practice-training").is_some());
}

#[gpui::test]
async fn overview_empty_lists_disable_start_and_p_key_is_ignored(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    {
        let mut data = owner.borrow_mut();
        data.state.stats.total = 0;
        data.state.stats.difficult_lines.clear();
        data.state.gaps.gaps.clear();
    }
    let (fixture, visual) = open(cx, owner);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("No difficult lines yet."), "{tree}");
    assert!(tree.contains("No gaps found."), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::Practice).enabled);
    focus_view(&fixture, visual);
    fixture.owner.borrow_mut().actions.clear();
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
async fn p_key_starts_practice_and_overview_lists_are_virtualised(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    {
        let mut data = owner.borrow_mut();
        data.state.stats.total = 100;
        data.state.stats.difficult_lines = (0..100)
            .map(|index| DifficultLine {
                card: key(),
                line: vec![format!("line-{index}")],
                mistakes: 2,
                lapses: 1,
                difficulty: 5.0,
            })
            .collect();
        data.state.gaps.gaps = (0..100)
            .map(|index| CoverageGap {
                line: vec![format!("gap-{index}")],
                opponent_move: "e5".to_owned(),
                position: key(),
                games: None,
            })
            .collect();
    }
    let (fixture, visual) = open(cx, owner);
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
    visual.simulate_keystrokes("p");
    settle(visual);
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
    draw(visual);
    assert!(visual.debug_bounds("practice-training").is_some());
}

#[gpui::test]
async fn training_shows_board_totals_hints_and_keyboard_activation(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    draw(visual);
    assert!(visual.debug_bounds("practice-training").is_some());
    assert!(visual.debug_bounds("practice-board-column").is_some());
    assert!(visual.debug_bounds("practice-totals").is_some());
    assert!(visual.debug_bounds("practice-card-prompt").is_some());
    let tree = a11y(visual);
    for expected in [
        "\"label\": \"Opening practice\"",
        "\"label\": \"Make your move on the board.\"",
        "\"label\": \"Correct: 0\"",
        "\"label\": \"Wrong: 0\"",
        "\"label\": \"Streak: 0\"",
        "\"label\": \"Best streak: 0\"",
        "\"label\": \"Remaining: 2\"",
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

    fixture.owner.borrow_mut().actions.clear();
    right_circle(visual, BoardOrientation::WhiteBottom, "a1");
    assert!(actions(&fixture).is_empty());
    click_debug(visual, "practice-button-RevealHint");
    let tree = a11y(visual);
    assert!(tree.contains("Hint 1 of 3"), "{tree}");
    assert!(tree.contains("Move a piece: pawn"), "{tree}");
    assert!(board_state(&fixture, visual).circles.is_empty());

    click_debug(visual, "practice-button-RevealHint");
    let tree = a11y(visual);
    assert!(tree.contains("Hint 2 of 3"), "{tree}");
    assert!(tree.contains("Move from e2 to e4"), "{tree}");
    let state = board_state(&fixture, visual);
    assert_eq!(state.circles.len(), 2);
    assert_eq!(state.circles[0].square, Square::E2);
    assert_eq!(state.circles[1].square, Square::E4);

    click_debug(visual, "practice-button-RevealHint");
    let tree = a11y(visual);
    assert!(tree.contains("Hint 3 of 3"), "{tree}");
    assert!(tree.contains("Answer: e4"), "{tree}");
    assert!(board_state(&fixture, visual).circles.is_empty());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);

    click_debug(visual, "practice-button-BackToOverview");
    assert_eq!(last_action(&fixture), Some(PracticeAction::BackToOverview));
    draw(visual);
    assert!(visual.debug_bounds("practice-overview").is_some());
}

#[gpui::test]
async fn keyboard_tab_and_enter_activate_in_training(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    fixture.owner.borrow_mut().actions.clear();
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
async fn correct_and_wrong_board_moves_show_feedback_and_never_leak_the_solution(
    cx: &mut TestAppContext,
) {
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::Answer(parse_move(&Chess::default(), "e4")))
    );
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(tree.contains("Next"), "{tree}");
    assert!(board_state(&fixture, visual).read_only);
    assert!(visual.debug_bounds("practice-feedback").is_some());
    click_debug(visual, "practice-button-Next");
    let tree = a11y(visual);
    assert!(tree.contains("Correct: 1"), "{tree}");
    assert!(tree.contains("Remaining: 1"), "{tree}");
    draw(visual);
    assert!(visual.debug_bounds("practice-card-prompt").is_some());

    play_squares(visual, BoardOrientation::WhiteBottom, "d2", "d4");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::Answer(parse_move(
            &after_moves(&["e4", "e5"]),
            "d4"
        )))
    );
    let tree = a11y(visual);
    assert!(tree.contains("Wrong move: d4."), "{tree}");
    assert!(
        tree.contains("The card will be asked again later."),
        "{tree}"
    );
    assert!(
        !tree.contains("Nf3"),
        "wrong feedback leaked solution: {tree}"
    );
    assert!(visual.debug_bounds("practice-hint").is_none());
    assert!(board_state(&fixture, visual).circles.is_empty());
    assert!(board_state(&fixture, visual).read_only);
    let before = actions(&fixture).len();
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert_eq!(actions(&fixture).len(), before);
}

#[gpui::test]
async fn show_answer_reveals_solution_then_next_saves_and_finishes_session(
    cx: &mut TestAppContext,
) {
    let owner = owner(ONE_CARD, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    click_debug(visual, "practice-button-ShowAnswer");
    let tree = a11y(visual);
    assert!(tree.contains("Answer: e4."), "{tree}");
    assert!(
        tree.contains("The card will be asked again later."),
        "{tree}"
    );
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::Next).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    assert!(board_state(&fixture, visual).read_only);
    let before = actions(&fixture).len();
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert_eq!(actions(&fixture).len(), before);

    click_debug(visual, "practice-button-Next");
    draw(visual);
    assert!(visual.debug_bounds("practice-result").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("Session complete"), "{tree}");
    assert!(tree.contains("Correct: 0"), "{tree}");
    assert!(tree.contains("Remaining: 0"), "{tree}");
    assert!(
        tree.contains(
            "You finished all cards in this session. Progress is saved in the background."
        ),
        "{tree}"
    );
}

#[gpui::test]
async fn correct_answer_next_reaches_result_and_switches_overview_and_session(
    cx: &mut TestAppContext,
) {
    let owner = owner(ONE_CARD, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert_eq!(board_state(&fixture, visual).circles.len(), 0);
    click_debug(visual, "practice-button-Next");
    draw(visual);
    assert!(visual.debug_bounds("practice-result").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("Correct: 1"), "{tree}");
    assert!(tree.contains("Remaining: 0"), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::Practice).enabled);
    assert!(command(&commands, CommandId::BackToOverview).enabled);
    click_debug(visual, "practice-button-BackToOverview");
    draw(visual);
    assert!(visual.debug_bounds("practice-overview").is_some());
    fixture.owner.borrow_mut().actions.clear();
    click_debug(visual, "practice-button-Practice");
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
    draw(visual);
    assert!(visual.debug_bounds("practice-result").is_some());
}

#[gpui::test]
async fn saving_and_saved_status_are_visible_after_answering(cx: &mut TestAppContext) {
    let owner = owner(ONE_CARD, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert!(matches!(
        fixture.owner.borrow().state.save,
        PracticeSaveState::Saving
    ));
    let tree = a11y(visual);
    assert!(tree.contains("Saving progress…"), "{tree}");
    fixture
        .owner
        .borrow_mut()
        .set_save(PracticeSaveState::Saved);
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("practice-save-status").is_some());
    assert!(a11y(visual).contains("Progress saved."));
}

#[gpui::test]
async fn failed_save_is_reported_with_retry_action(cx: &mut TestAppContext) {
    let owner = owner(ONE_CARD, Color::White);
    let (fixture, visual) = open(cx, owner);
    let error = PracticeError::Write {
        path: PathBuf::from("/data/progress.json"),
        source: io::Error::new(io::ErrorKind::PermissionDenied, "read-only"),
    };
    fixture
        .owner
        .borrow_mut()
        .set_save(PracticeSaveState::Failed(Arc::new(error)));
    refresh(&fixture, visual);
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
    fixture.owner.borrow_mut().actions.clear();
    click_debug(visual, "practice-button-RetrySave");
    assert_eq!(last_action(&fixture), Some(PracticeAction::RetrySave));
    refresh(&fixture, visual);
    draw(visual);
    assert!(visual.debug_bounds("practice-save-error").is_none());
    assert!(a11y(visual).contains("Saving progress…"));
}

#[gpui::test]
async fn action_error_and_notices_show_messages_and_dismiss_clears_error(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    {
        let mut data = owner.borrow_mut();
        data.state.notice = Some(PracticeNotice::UnreadableFile {
            path: PathBuf::from("/data/repertoire.progress.json"),
            backup: PathBuf::from("/data/repertoire.progress.json.bak"),
        });
        data.fail_next(PracticeError::NoCurrentCard);
    }
    let (fixture, visual) = open(cx, owner);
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
    fixture.owner.borrow_mut().fail_update = None;
    click_debug(visual, "practice-action-error-dismiss");
    draw(visual);
    assert!(visual.debug_bounds("practice-action-error").is_none());
}

#[gpui::test]
async fn notice_for_newer_version_is_visible_before_practice(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    owner.borrow_mut().state.notice = Some(PracticeNotice::NewerVersion {
        path: PathBuf::from("/data/new.progress.json"),
        version: 7,
    });
    let (fixture, visual) = open(cx, owner);
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains("was written by a newer version (7) and stays untouched."),
        "{tree}"
    );
    assert!(
        tree.contains("Update Kingfisher to use it; practice can continue without saving."),
        "{tree}"
    );
    let _ = fixture;
}

#[gpui::test]
async fn training_without_card_and_black_orientation_render_safely(cx: &mut TestAppContext) {
    let black_owner = owner(PGN, Color::Black);
    let (fixture, visual) = open(cx, black_owner);
    click_debug(visual, "practice-button-Practice");
    draw(visual);
    let orientation = board_state(&fixture, visual).orientation;
    assert_eq!(orientation, BoardOrientation::BlackBottom);
    play_squares(visual, BoardOrientation::BlackBottom, "e7", "e5");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::Answer(parse_move(
            &after_moves(&["e4"]),
            "e5"
        )))
    );

    let empty_owner = owner(ONE_CARD, Color::White);
    {
        let mut data = empty_owner.borrow_mut();
        data.state.screen = PracticeScreen::Training(PracticeTraining {
            card: None,
            totals: SessionTotals::default(),
            hint: None,
            hint_level: None,
            feedback: None,
        });
    }
    let (empty_fixture, empty_visual) = open(cx, empty_owner);
    draw(empty_visual);
    assert!(
        empty_visual
            .debug_bounds("practice-training-empty")
            .is_some()
    );
    assert!(a11y(empty_visual).contains("No cards are waiting to be practised."));
    let commands = empty_fixture
        .view
        .read_with(empty_visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);
}

#[gpui::test]
async fn command_table_and_missing_screen_cover_unavailable_states(cx: &mut TestAppContext) {
    review_style(cx);
    let none = build_commands(None, Language::English);
    assert!(none.iter().all(|command| !command.enabled));
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    draw(visual);
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Practice).key, "P");
    assert!(!command(&commands, CommandId::RetrySave).enabled);
    assert!(!command(&commands, CommandId::BackToOverview).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    let mut state = fixture.owner.borrow().state();
    assert!(state.stats.total > 0);
    state.screen = PracticeScreen::Training(PracticeTraining {
        card: None,
        totals: SessionTotals::default(),
        hint: Some(Hint::Answer { moves: Vec::new() }),
        hint_level: Some(HintLevel::Three),
        feedback: Some(PracticeFeedback::Wrong { played: None }),
    });
    let commands = build_commands(Some(&state), Language::English);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
    assert!(!command(&commands, CommandId::BackToOverview).enabled);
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
    let _ = super::totals_items(
        language,
        SessionTotals {
            correct: 2,
            wrong: 1,
            streak: 2,
            best_streak: 3,
            remaining: 4,
            hint_level: Some(HintLevel::Two),
        },
    );
    assert_eq!(format_number(Language::English, 6.5, 1), "6.5");
}

#[gpui::test]
async fn overview_empty_line_and_missing_games_use_starting_position(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    {
        let mut data = owner.borrow_mut();
        data.state.stats = PracticeStats {
            total: 2,
            due_today: 0,
            learned: 0,
            new_available: 2,
            next_due: None,
            difficult_lines: vec![DifficultLine {
                card: key(),
                line: Vec::new(),
                mistakes: 0,
                lapses: 0,
                difficulty: 1.0,
            }],
        };
        data.state.gaps = CoverageReport {
            gaps: vec![CoverageGap {
                line: Vec::new(),
                opponent_move: String::new(),
                position: key(),
                games: None,
            }],
        };
    }
    let (_fixture, visual) = open(cx, owner);
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains("Starting position — mistakes 0, lapses 0, difficulty 1.0"),
        "{tree}"
    );
    assert!(tree.contains("\"label\": \"Starting position\""), "{tree}");
}

#[gpui::test]
async fn overview_rows_and_feedback_handle_missing_played_move(cx: &mut TestAppContext) {
    let stale_owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, stale_owner);
    fixture.view.update(visual, |view, cx| {
        drop(view.render_difficult_row(999, cx));
        drop(view.render_gap_row(999, cx));
        view.state = None;
        drop(view.render_difficult_row(0, cx));
        drop(view.render_gap_row(0, cx));
    });
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    if let PracticeScreen::Training(training) = &mut fixture.owner.borrow_mut().state.screen {
        training.feedback = Some(PracticeFeedback::Correct {
            played: None,
            opponent: None,
        });
    }
    refresh(&fixture, visual);
    assert!(a11y(visual).contains("Correct: —."));
    if let PracticeScreen::Training(training) = &mut fixture.owner.borrow_mut().state.screen {
        training.feedback = Some(PracticeFeedback::Wrong { played: None });
    }
    refresh(&fixture, visual);
    assert!(a11y(visual).contains("Wrong move: —."));
}

#[gpui::test]
async fn whole_line_correct_answer_shows_opponent_reply(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-mode-whole");
    click_debug(visual, "practice-button-Practice");
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(tree.contains("Opponent played e5."), "{tree}");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::Answer(parse_move(&Chess::default(), "e4")))
    );
}

#[gpui::test]
async fn training_shows_zero_hint_level_and_narrow_layout(cx: &mut TestAppContext) {
    let owner = owner(PGN, Color::White);
    let (fixture, visual) = open(cx, owner);
    click_debug(visual, "practice-button-Practice");
    if let PracticeScreen::Training(training) = &mut fixture.owner.borrow_mut().state.screen {
        training.hint = Some(Hint::Piece {
            roles: vec![PieceRole::Pawn],
        });
        training.hint_level = None;
    }
    refresh(&fixture, visual);
    assert!(a11y(visual).contains("Hint 0 of 3"));
    visual.simulate_resize(size(px(700.0), px(600.0)));
    settle(visual);
    draw(visual);
    assert!(visual.debug_bounds("practice-training").is_some());
    assert!(visual.debug_bounds("practice-board-column").is_some());
    assert!(board_state(&fixture, visual).side <= 340.0);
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
