#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "view tests drive real mouse and key events through whole setup and game sequences"
)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, Focusable, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px,
    size,
};
use kingfisher_app::play_engine::{
    BookForm, ClockFace, ClockForm, ClockMode, ColourChoice, DrawReason, EngineChoice,
    EngineFailure, EngineFailureChoice, GameResult, GameSnapshot, GameState, Millis, MoveSnapshot,
    PlayError, PlayScreen, PlaySessionId, PlaySnapshot, PlayerForm, PlayerSnapshot, SetupEdit,
    SetupError, SetupField, SetupForm, SetupProblem, SetupView, SideSlot, StartFailure,
    StartFailureReason, StartForm, StrengthKind, WinReason,
};
use kingfisher_app::run_engine::{EngineBinary, EngineError};
use kingfisher_domain::count_material::MaterialPoints;
use shakmaty::{Chess, Color, Square};

use super::PlayEngineView;
use super::build_commands::{CommandId, command_enabled, command_key, command_name};
use super::build_inputs::FieldInput;
use super::compute_layout::{BoardLayout, board_side_for};
use super::connect_play::{PlayAccess, PlayAction, PlayEvent};
use super::translate_errors::{
    engine_failure_text, play_error_problem, setup_error_text, setup_failure_text,
    setup_problem_text,
};
use super::translate_results::{result_outcome_text, result_reason_text};
use super::{ConfirmDialog, MoveRow};
use crate::apply_theme::{Theme, ThemeMode, ThemeSettings, apply_theme};
use crate::draw_board::{BoardGeometry, Orientation as BoardOrientation};
use crate::translate_text::Language;

type TickHandler = Box<dyn FnMut(&mut PlaySnapshot)>;

struct TabState {
    snapshot: Option<PlaySnapshot>,
    actions: Vec<PlayAction>,
    next_game: Option<GameSnapshot>,
    error: Option<PlayError>,
    tick: Option<TickHandler>,
}

impl TabState {
    fn new(snapshot: Option<PlaySnapshot>) -> Self {
        Self {
            snapshot,
            actions: Vec::new(),
            next_game: None,
            error: None,
            tick: None,
        }
    }
}

struct Fixture {
    view: Entity<PlayEngineView>,
    tab: Rc<RefCell<TabState>>,
    events: Rc<RefCell<Vec<PlayEvent>>>,
}

#[derive(Clone, Copy)]
struct OpenOptions {
    dark: bool,
    width: f32,
    height: f32,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            dark: false,
            width: 1280.0,
            height: 820.0,
        }
    }
}

fn install(cx: &mut TestAppContext, dark: bool) {
    cx.update(|cx| {
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        apply_theme(
            cx,
            ThemeSettings {
                mode,
                ..ThemeSettings::default()
            },
            false,
        );
        Language::English.apply(cx);
    });
}

fn apply_action(
    tab: &Rc<RefCell<TabState>>,
    action: &PlayAction,
) -> Result<Option<PlaySnapshot>, PlayError> {
    let mut state = tab.borrow_mut();
    state.actions.push(action.clone());
    if let Some(error) = state.error.take() {
        return Err(error);
    }
    let Some(mut snapshot) = state.snapshot.clone() else {
        return Ok(None);
    };
    match action {
        PlayAction::EditSetup(edit) => {
            if let PlayScreen::Setup(view) = &mut snapshot.screen {
                view.form.apply(edit.clone());
                view.problems = view.form.problems_with(&snapshot.engines);
                view.failure = None;
            }
        }
        PlayAction::StartGame => {
            let mut failure = None;
            if let PlayScreen::Setup(view) = &mut snapshot.screen {
                match view.form.setup_for("2026.12.30".into(), &snapshot.engines) {
                    Ok(_) => {}
                    Err(mut problems) => {
                        let first = problems.remove(0);
                        failure = Some(StartFailure {
                            field: first.field,
                            reason: StartFailureReason::Setup(first.problem),
                        });
                    }
                }
                if let Some(failure) = failure {
                    view.failure = Some(failure);
                } else if let Some(game) = state.next_game.take() {
                    snapshot.screen = PlayScreen::Game(game);
                } else {
                    snapshot.screen = PlayScreen::Starting;
                }
            }
        }
        PlayAction::CancelStart => {
            if matches!(snapshot.screen, PlayScreen::Starting) {
                let form = match &snapshot.screen {
                    PlayScreen::Setup(view) => view.form.clone(),
                    _ => SetupForm::default(),
                };
                snapshot.screen = PlayScreen::Setup(SetupView {
                    problems: form.problems_with(&snapshot.engines),
                    form,
                    failure: None,
                });
            }
        }
        PlayAction::Flip => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.bottom = !game.bottom;
            }
        }
        PlayAction::PlayAgain => {
            snapshot.session = PlaySessionId::new(snapshot.session.get() + 1);
            if let Some(game) = state.next_game.take() {
                snapshot.screen = PlayScreen::Game(game);
            } else if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.state = GameState::WhoseTurn(Color::White);
                game.moves = Arc::new(Vec::new());
                game.premove = None;
                game.can_take_back = false;
                game.resign_side = Some(Color::White);
                game.next_clock_change = None;
            }
        }
        PlayAction::ResolveFailure(choice) => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                match choice {
                    EngineFailureChoice::End => {
                        game.state = GameState::Over(GameResult::BlackWins(WinReason::Abandonment));
                        game.resign_side = None;
                        game.next_clock_change = None;
                    }
                    EngineFailureChoice::Restart => {
                        let side = match game.state {
                            GameState::EngineThinking { side, .. } => side,
                            _ => Color::White,
                        };
                        game.state = GameState::EngineThinking { side, paused: None };
                    }
                }
            }
        }
        PlayAction::Resign => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                let side = game.resign_side.unwrap_or(Color::White);
                game.state = GameState::Over(if side == Color::White {
                    GameResult::BlackWins(WinReason::Resignation)
                } else {
                    GameResult::WhiteWins(WinReason::Resignation)
                });
                game.resign_side = None;
                game.next_clock_change = None;
            }
        }
        PlayAction::Abort => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.state = GameState::Over(GameResult::Aborted);
                game.resign_side = None;
                game.next_clock_change = None;
            }
        }
        PlayAction::OfferDraw => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.draw_offer = Some(Color::White);
                game.can_offer_draw = false;
            }
        }
        PlayAction::AcceptDraw => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.draw_offer = None;
                game.state = GameState::Over(GameResult::Draw(DrawReason::Agreement));
                game.resign_side = None;
                game.next_clock_change = None;
            }
        }
        PlayAction::ClaimDraw => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                let reason = game
                    .claimable_draw
                    .unwrap_or(DrawReason::ThreefoldRepetition);
                game.claimable_draw = None;
                game.state = GameState::Over(GameResult::Draw(reason));
                game.resign_side = None;
                game.next_clock_change = None;
            }
        }
        PlayAction::CancelPremove => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.premove = None;
            }
        }
        PlayAction::QueuePremove(uci) => {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.premove = Some(*uci);
            }
        }
        PlayAction::Tick => {
            if let Some(tick) = state.tick.as_mut() {
                tick(&mut snapshot);
            }
        }
        PlayAction::PlayMove(_) | PlayAction::TakeBack => {}
    }
    state.snapshot = Some(snapshot.clone());
    Ok(Some(snapshot))
}

fn access(tab: Rc<RefCell<TabState>>) -> PlayAccess {
    let updater = Rc::clone(&tab);
    PlayAccess::new(
        move |_| tab.borrow().snapshot.clone(),
        move |_, action| apply_action(&updater, action),
    )
}

fn open(
    cx: &mut TestAppContext,
    snapshot: Option<PlaySnapshot>,
    options: OpenOptions,
) -> (Fixture, &mut VisualTestContext) {
    install(cx, options.dark);
    let tab = Rc::new(RefCell::new(TabState::new(snapshot)));
    let events = Rc::new(RefCell::new(Vec::new()));
    let events_handle = Rc::clone(&events);
    let view_access = access(Rc::clone(&tab));
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = PlayEngineView::new(view_access, cx);
        view.set_event_handler(move |event, _| events_handle.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_resize(size(px(options.width), px(options.height)));
    for _ in 0..4 {
        draw(visual);
    }
    (Fixture { view, tab, events }, visual)
}

fn leak(id: &str) -> &'static str {
    Box::leak(id.to_owned().into_boxed_str())
}

fn draw(visual: &mut VisualTestContext) {
    for _ in 0..2 {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        visual.run_until_parked();
    }
}

fn bounds(visual: &mut VisualTestContext, id: &str) -> Bounds<Pixels> {
    visual
        .debug_bounds(leak(id))
        .unwrap_or_else(|| panic!("missing bounds for {id}"))
}

fn click(visual: &mut VisualTestContext, id: &str) {
    let bounds = bounds(visual, id);
    visual.simulate_click(bounds.center(), Modifiers::none());
    draw(visual);
}

fn click_point(visual: &mut VisualTestContext, point: gpui::Point<Pixels>) {
    visual.simulate_click(point, Modifiers::none());
    draw(visual);
}

fn type_into(visual: &mut VisualTestContext, id: &str, text: &str) {
    let wrapper = bounds(visual, id);
    let target = point(
        wrapper.origin.x + wrapper.size.width / 2.0,
        wrapper.origin.y + wrapper.size.height - px(24.0),
    );
    visual.simulate_click(target, Modifiers::none());
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_keystrokes("backspace");
    if !text.is_empty() {
        visual.simulate_input(text);
    }
    draw(visual);
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
}

fn assert_contains(tree: &str, expected: &[&str]) {
    for text in expected {
        assert!(tree.contains(text), "missing {text} in {tree}");
    }
}

fn engines() -> Vec<EngineChoice> {
    vec![
        EngineChoice {
            name: "Stockfish 17.1".into(),
            binary: EngineBinary::new("/engines/stockfish"),
        },
        EngineChoice {
            name: "Lc0".into(),
            binary: EngineBinary::new("/engines/lc0"),
        },
    ]
}

fn setup_snapshot(form: SetupForm) -> PlaySnapshot {
    let engines = engines();
    let problems = form.problems_with(&engines);
    PlaySnapshot {
        session: PlaySessionId::new(1),
        screen: PlayScreen::Setup(SetupView {
            form,
            problems,
            failure: None,
        }),
        engines,
    }
}

fn default_setup() -> PlaySnapshot {
    setup_snapshot(SetupForm::default())
}

fn active_state(state: &GameState) -> bool {
    !matches!(state, GameState::SettingUp | GameState::Over(_))
}

fn base_game(state: GameState) -> GameSnapshot {
    let active = active_state(&state);
    GameSnapshot {
        state,
        white: PlayerSnapshot {
            name: "Alice".into(),
            engine: false,
        },
        black: PlayerSnapshot {
            name: "Bob".into(),
            engine: false,
        },
        position: Chess::new(),
        last_move: None,
        moves: Arc::new(Vec::new()),
        material: MaterialPoints(0),
        white_clock: None,
        black_clock: None,
        next_clock_change: None,
        premove: None,
        premove_allowed: false,
        bottom: Color::White,
        can_take_back: false,
        resign_side: active.then_some(Color::White),
        claimable_draw: None,
        draw_offer: None,
        can_offer_draw: active,
        abort_asks: false,
    }
}

fn game_snapshot(session: u64, game: GameSnapshot) -> PlaySnapshot {
    PlaySnapshot {
        session: PlaySessionId::new(session),
        screen: PlayScreen::Game(game),
        engines: engines(),
    }
}

fn active_game() -> PlaySnapshot {
    game_snapshot(1, base_game(GameState::WhoseTurn(Color::White)))
}

fn running_game() -> PlaySnapshot {
    let mut game = base_game(GameState::WhoseTurn(Color::Black));
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.black.name = "Alice".into();
    game.bottom = Color::Black;
    game.moves = Arc::new(vec![
        MoveSnapshot {
            side: Color::White,
            number: 1,
            san: "e4".into(),
        },
        MoveSnapshot {
            side: Color::Black,
            number: 1,
            san: "e5".into(),
        },
    ]);
    game.last_move = Some((Square::E2, Square::E4));
    game.material = MaterialPoints(3);
    game.white_clock = Some(ClockFace {
        remaining: Millis(12_300),
        text: "00:12.3".into(),
        low: true,
        active: false,
    });
    game.black_clock = Some(ClockFace {
        remaining: Millis(90_000),
        text: "01:30".into(),
        low: false,
        active: true,
    });
    game.next_clock_change = Some(Millis(100));
    game.can_take_back = true;
    game.resign_side = Some(Color::Black);
    game_snapshot(1, game)
}

fn finished_game(result: GameResult) -> PlaySnapshot {
    let mut game = base_game(GameState::Over(result));
    game.resign_side = None;
    game_snapshot(1, game)
}

fn field_error(form: &SetupForm, field: SetupField) -> Option<SetupProblem> {
    form.problems()
        .into_iter()
        .find(|error| error.field == field)
        .map(|error| error.problem)
}

#[gpui::test]
async fn setup_shows_fields_explains_errors_and_keeps_start_pressable(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Set up a game",
            "White",
            "Black",
            "Colours",
            "Random colours",
            "Swap colours",
            "Clock",
            "Different clocks",
            "Starting position",
            "Opening book",
            "Start game",
        ],
    );
    for id in [
        "play-first-name-wrap",
        "play-second-name-wrap",
        "play-first-clock-initial-wrap",
        "play-first-clock-increment-wrap",
        "play-start-game",
    ] {
        assert!(visual.debug_bounds(leak(id)).is_some(), "missing {id}");
    }
    let button = bounds(visual, "play-start-game");
    let area = bounds(visual, "play-start-area");
    assert!(button.size.width < area.size.width);
    assert!(f32::from(button.size.width) < 220.0);
    type_into(visual, "play-first-name-wrap", "");
    assert!(setup_view(&fixture).problems.is_empty());
    let tree = a11y(visual);
    assert!(!tree.contains("Enter a name."));
    type_into(visual, "play-first-clock-initial-wrap", "x");
    assert_eq!(
        view_field_problem(&fixture, SetupField::FirstClock),
        Some(SetupProblem::NotANumber)
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Enter a number."]);
    fixture.view.read_with(visual, |view, _| {
        assert!(
            view.commands(Language::English)
                .iter()
                .any(|item| item.id == CommandId::StartGame && item.enabled)
        )
    });
    click(visual, "play-start-game");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
    assert!(visual.debug_bounds("play-start-summary").is_some());
    assert!(visual.debug_bounds("play-failure-first-clock").is_some());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["Cannot start yet:", "First clock: Enter a number."],
    );
    type_into(visual, "play-first-clock-initial-wrap", "3");
    assert!(visual.debug_bounds("play-error-first-clock").is_none());
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-starting").is_some());
}

fn setup_form(fixture: &Fixture) -> SetupForm {
    setup_view(fixture).form
}

fn view_field_problem(fixture: &Fixture, field: SetupField) -> Option<SetupProblem> {
    setup_view(fixture)
        .problems
        .into_iter()
        .find(|error| error.field == field)
        .map(|error| error.problem)
}

fn setup_view(fixture: &Fixture) -> SetupView {
    let snapshot = fixture.tab.borrow().snapshot.clone().expect("snapshot");
    match snapshot.screen {
        PlayScreen::Setup(view) => view,
        PlayScreen::Game(_) | PlayScreen::Starting => panic!("expected setup"),
    }
}

#[gpui::test]
async fn setup_without_engines_says_so_and_offers_install(cx: &mut TestAppContext) {
    let mut snapshot = default_setup();
    snapshot.engines.clear();
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["No chess engine is installed.", "Install engine"]);
    click(visual, "play-install-engine");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PlayEvent::InstallEngine]
    );
    click(visual, "play-first-engine");
    assert_eq!(
        view_field_problem(&fixture, SetupField::FirstPlayer),
        Some(SetupProblem::EmptyEnginePath)
    );
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["No engine selected", "Choose an installed engine."],
    );
    click(visual, "play-start-game");
    assert!(
        visual.debug_bounds("play-start-summary").is_some(),
        "{}",
        a11y(visual)
    );
    assert!(visual.debug_bounds("play-failure-first-player").is_some());
    click(visual, "play-first-person");
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-starting").is_some());
    assert_eq!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .filter(|action| matches!(action, PlayAction::StartGame))
            .count(),
        2
    );
}

#[gpui::test]
async fn setup_controls_apply_edits_and_show_field_problems(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    click(visual, "play-colours-swap");
    assert_eq!(setup_form(&fixture).colours, ColourChoice::FirstBlack);
    let tree = a11y(visual);
    assert!(tree.contains("\"label\": \"White\""));
    assert!(tree.contains("\"label\": \"Black\""));
    click(visual, "play-colours-random");
    assert_eq!(setup_form(&fixture).colours, ColourChoice::Random);
    let tree = a11y(visual);
    assert_contains(&tree, &["Player 1", "Player 2"]);
    type_into(visual, "play-first-name-wrap", "One");
    click(visual, "play-colours-swap");
    assert_eq!(setup_form(&fixture).second.name, "One");
    click(visual, "play-colours-random");
    assert_eq!(setup_form(&fixture).colours, ColourChoice::FirstWhite);
    click(visual, "play-first-engine");
    {
        let form = setup_form(&fixture);
        let PlayerForm::Engine { binary, .. } = &form.first.player else {
            panic!("engine expected");
        };
        assert_eq!(
            binary.as_ref().map(|item| item.path.as_path()),
            Some(std::path::Path::new("/engines/stockfish"))
        );
    }
    click(visual, "play-first-engine-1");
    click(visual, "play-first-strength-nodes");
    type_into(visual, "play-first-strength-wrap", "500");
    click(visual, "play-first-strength-depth");
    let tree = a11y(visual);
    assert_contains(&tree, &["Depth (plies)"]);
    click(visual, "play-first-strength-time");
    let form = setup_form(&fixture);
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    click(visual, "play-first-strength-time-per-move");
    type_into(visual, "play-first-strength-wrap", "250");
    click(visual, "play-clock-first-preset-5-0");
    let form = setup_form(&fixture);
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "5".into(),
            increment_seconds: "0".into()
        }
    );
    assert_eq!(form.second.clock, form.first.clock);
    click(visual, "play-different-clocks");
    assert!(setup_form(&fixture).different_clocks);
    click(visual, "play-clock-second-preset-none");
    assert_eq!(setup_form(&fixture).second.clock, ClockForm::Unlimited);
    assert!(matches!(
        setup_form(&fixture).first.clock,
        ClockForm::Timed { .. }
    ));
    click(visual, "play-clock-second-preset-3-2");
    type_into(visual, "play-second-clock-initial-wrap", "x");
    assert_eq!(
        view_field_problem(&fixture, SetupField::SecondClock),
        Some(SetupProblem::NotANumber)
    );
    type_into(visual, "play-second-clock-initial-wrap", "0");
    type_into(visual, "play-second-clock-increment-wrap", "0");
    assert!(matches!(
        view_field_problem(&fixture, SetupField::SecondClock),
        Some(SetupProblem::InvalidClock(_))
    ));
    type_into(visual, "play-second-clock-initial-wrap", "60");
    assert!(visual.debug_bounds("play-error-second-clock").is_none());
    click(visual, "play-start-fen");
    assert_eq!(setup_form(&fixture).start, StartForm::Fen(String::new()));
    type_into(visual, "play-fen-wrap", "bad");
    assert_eq!(
        view_field_problem(&fixture, SetupField::StartPosition),
        Some(SetupProblem::InvalidFen)
    );
    type_into(visual, "play-fen-wrap", "8/8/8/8/8/8/8/K6k w - - 0 1");
    assert!(visual.debug_bounds("play-error-start-position").is_none());
    click(visual, "play-start-standard");
    click(visual, "play-book-enabled");
    type_into(visual, "play-book-path-wrap", "book.txt");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::UnsupportedBookFormat)
    );
    type_into(visual, "play-book-path-wrap", "book.bin");
    type_into(visual, "play-book-max-plies-wrap", "0");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::ZeroMaxPlies)
    );
    type_into(visual, "play-book-max-plies-wrap", "40");
    click(visual, "play-start-book");
    assert_eq!(
        view_field_problem(&fixture, SetupField::StartPosition),
        Some(SetupProblem::BookDoesNotDefineStart)
    );
    type_into(visual, "play-book-path-wrap", "book.pgn");
    assert!(visual.debug_bounds("play-error-start-position").is_none());
    click(visual, "play-start-fen");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::BookIsStartOnly)
    );
    click(visual, "play-start-standard");
    click(visual, "play-book-enabled");
    assert_eq!(setup_form(&fixture).book, BookForm::Disabled);
    click(visual, "play-start-book");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::MissingOpeningBook)
    );
    click(visual, "play-start-standard");
    assert_eq!(view_field_problem(&fixture, SetupField::OpeningBook), None);
}

#[gpui::test]
async fn setup_applies_clicked_book_path_limit_and_name_edits(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    click(visual, "play-book-enabled");
    type_into(visual, "play-book-path-wrap", "book.bin");
    type_into(visual, "play-book-max-plies-wrap", "12");
    type_into(visual, "play-first-name-wrap", "Garry");
    type_into(visual, "play-second-name-wrap", "Veselin");
    let form = setup_form(&fixture);
    assert_eq!(form.first.name, "Garry");
    assert_eq!(form.second.name, "Veselin");
    assert_eq!(
        form.book,
        BookForm::Enabled {
            path: "book.bin".into(),
            max_plies: "12".into()
        }
    );
    assert_eq!(
        form.settings().map(|settings| settings.start),
        Some(kingfisher_app::play_engine::StartChoice::Standard)
    );
}

#[gpui::test]
async fn setup_unsupported_engine_binary_is_a_field_problem(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/missing/engine")),
    });
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["This engine is not installed any more."]);
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    assert!(visual.debug_bounds("play-failure-first-player").is_some());
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
}

#[gpui::test]
async fn game_shows_board_names_clocks_material_moves_and_status(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Stockfish 17.1",
            "Engine",
            "Alice",
            "00:12.3",
            "Low time",
            "01:30",
            "+3",
            "White leads by 3 points",
            "1. e4 e5",
            "Move 1. e4 e5",
            "Black to move",
            "Take back",
            "Resign",
            "Abort",
            "Flip board",
        ],
    );
    assert!(visual.debug_bounds("enter-move-hit").is_some());
    assert!(visual.debug_bounds("play-clock-white").is_some());
    assert!(visual.debug_bounds("play-player-black").is_some());
    assert!(visual.debug_bounds("play-result").is_none());
    click(visual, "play-flip");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    let PlayScreen::Game(game) = snapshot.screen else {
        panic!("game expected");
    };
    assert_eq!(game.bottom, Color::White);
    assert!(focused_is_board(&fixture.view, visual));
}

fn focused_is_board(view: &Entity<PlayEngineView>, visual: &mut VisualTestContext) -> bool {
    visual.update(|window, cx| {
        let handle = view.read(cx).board_focus_handle(cx);
        window.focused(cx).is_some_and(|focused| focused == handle)
    })
}

#[gpui::test]
async fn game_board_click_plays_person_move_and_focus_stays_on_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    let board = bounds(visual, "enter-move-hit");
    let side = f32::from(board.size.width);
    let geometry = BoardGeometry::new(side, BoardOrientation::WhiteBottom);
    let square_point = |name: &str| {
        let square: Square = name.parse().unwrap_or(Square::A1);
        let (x, y) = geometry.square_center(square).unwrap_or((0.0, 0.0));
        point(board.origin.x + px(x), board.origin.y + px(y))
    };
    click_point(visual, square_point("e2"));
    click_point(visual, square_point("e4"));
    let moves: Vec<PlayAction> = fixture
        .tab
        .borrow()
        .actions
        .iter()
        .filter(|action| matches!(action, PlayAction::PlayMove(_)))
        .cloned()
        .collect();
    assert_eq!(moves.len(), 1);
    let PlayAction::PlayMove(mv) = moves[0] else {
        panic!("move expected");
    };
    assert_eq!(mv.from(), Some(Square::E2));
    assert_eq!(mv.to(), Square::E4);
    assert!(focused_is_board(&fixture.view, visual));
}

#[gpui::test]
async fn game_takeback_abort_and_premove_controls_send_actions(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-takeback");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::TakeBack))
    );
    assert!(focused_is_board(&fixture.view, visual));
    click(visual, "play-abort");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Abort))
    );
    assert!(focused_is_board(&fixture.view, visual));
    let mut premove_snapshot = active_game();
    let PlayScreen::Game(game) = &mut premove_snapshot.screen else {
        panic!("game expected");
    };
    game.black.name = "Alice".into();
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.bottom = Color::Black;
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: None,
    };
    game.premove_allowed = true;
    game.resign_side = Some(Color::Black);
    let (fixture, visual) = open(cx, Some(premove_snapshot), OpenOptions::default());
    let board = bounds(visual, "enter-move-hit");
    let side = f32::from(board.size.width);
    let geometry = BoardGeometry::new(side, BoardOrientation::BlackBottom);
    let square_point = |name: &str| {
        let square: Square = name.parse().unwrap_or(Square::A1);
        let (x, y) = geometry.square_center(square).unwrap_or((0.0, 0.0));
        point(board.origin.x + px(x), board.origin.y + px(y))
    };
    click_point(visual, square_point("e7"));
    click_point(visual, square_point("e5"));
    assert!(fixture.tab.borrow().actions.iter().any(|action| {
        matches!(action, PlayAction::QueuePremove(uci) if uci.to_string() == "e7e5")
    }));
    let tree = a11y(visual);
    assert_contains(&tree, &["Premove: e7e5", "Cancel premove"]);
    click(visual, "play-cancel-premove");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::CancelPremove))
    );
    assert!(focused_is_board(&fixture.view, visual));
}

#[gpui::test]
async fn resign_asks_a_question_and_buttons_and_escape_work(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-resign");
    assert!(visual.debug_bounds("play-resign-dialog").is_some());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Resign the game?",
            "Do you really want to resign?",
            "Resign",
            "Cancel",
        ],
    );
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Resign))
    );
    click(visual, "play-resign-cancel");
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Resign))
    );
    assert!(focused_is_board(&fixture.view, visual));
    click(visual, "play-resign");
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(focused_is_board(&fixture.view, visual));
    click(visual, "play-resign");
    click(visual, "play-resign-confirm");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Resign))
    );
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
    assert!(focused_is_board(&fixture.view, visual));
}

#[gpui::test]
async fn resign_dialog_buttons_are_reachable_with_tab(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-resign");
    let cancel = bounds(visual, "play-resign-cancel");
    let confirm = bounds(visual, "play-resign-confirm");
    assert!(cancel.origin.x < confirm.origin.x);
    visual.simulate_keystrokes("tab");
    draw(visual);
    let tree = a11y(visual);
    assert_contains(&tree, &["Resign the game?"]);
    visual.simulate_keystrokes("shift-tab");
    draw(visual);
    visual.simulate_keystrokes("space");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
}

#[gpui::test]
async fn engine_failure_shows_message_and_offers_restart_and_end(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    let PlayScreen::Game(game) = &mut snapshot.screen else {
        panic!("game expected");
    };
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: Some(EngineFailure::Engine(EngineError::Silent)),
    };
    game.resign_side = Some(Color::Black);
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Stockfish 17.1: engine failed",
            "The engine did not answer in time.",
            "Restart the engine or end the game.",
            "Restart engine",
            "End game",
        ],
    );
    click(visual, "play-restart-engine");
    assert!(fixture.tab.borrow().actions.iter().any(|action| matches!(
        action,
        PlayAction::ResolveFailure(EngineFailureChoice::Restart)
    )));
    assert!(focused_is_board(&fixture.view, visual));
    let mut snapshot = active_game();
    let PlayScreen::Game(game) = &mut snapshot.screen else {
        panic!("game expected");
    };
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: Some(EngineFailure::IllegalMove {
            text: "e2e5".into(),
        }),
    };
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["The engine returned an illegal move: e2e5"]);
    click(visual, "play-end-game");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::ResolveFailure(EngineFailureChoice::End)))
    );
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["Black wins", "Engine failure", "Analyse", "Play again"],
    );
}

#[gpui::test]
async fn finished_game_shows_result_reason_and_actions(cx: &mut TestAppContext) {
    let (fixture, visual) = open(
        cx,
        Some(finished_game(GameResult::WhiteWins(WinReason::Checkmate))),
        OpenOptions::default(),
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["White wins", "Checkmate", "Analyse", "Play again"]);
    assert!(!fixture.view.read_with(visual, |view, _| {
        view.commands(Language::English)
            .iter()
            .find(|item| item.id == CommandId::TakeBack)
            .map(|item| item.enabled)
            .unwrap_or(true)
    }));
    click(visual, "play-analyse");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PlayEvent::OpenAnalysis]
    );
    click(visual, "play-play-again");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::PlayAgain))
    );
    assert!(focused_is_board(&fixture.view, visual));
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    assert_eq!(snapshot.session, PlaySessionId::new(2));
    let tree = a11y(visual);
    assert_contains(&tree, &["White to move", "No moves yet."]);
}

#[gpui::test]
async fn abort_shows_aborted_result_and_play_again_restarts(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    click(visual, "play-abort");
    let tree = a11y(visual);
    assert_contains(&tree, &["Game aborted", "The game was aborted."]);
    click(visual, "play-play-again");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::PlayAgain))
    );
}

#[gpui::test]
async fn clock_redraws_only_at_the_next_visible_digit(cx: &mut TestAppContext) {
    let tab = Rc::new(RefCell::new(TabState::new(Some(running_game()))));
    {
        let mut state = tab.borrow_mut();
        state.tick = Some(Box::new(|snapshot| {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                if let Some(white) = &mut game.white_clock {
                    white.remaining = Millis(12_000);
                    white.text = "00:12.0".into();
                }
                game.next_clock_change = Some(Millis(1000));
            }
        }));
    }
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    assert_eq!(tick_count(&fixture.tab), 0);
    visual_advance(fixture.visual, Duration::from_millis(99));
    assert_eq!(tick_count(&fixture.tab), 0);
    visual_advance(fixture.visual, Duration::from_millis(1));
    assert_eq!(tick_count(&fixture.tab), 1);
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    let PlayScreen::Game(game) = snapshot.screen else {
        panic!("game expected");
    };
    assert_eq!(game.white_clock.unwrap().text, "00:12.0");
    visual_advance(fixture.visual, Duration::from_millis(999));
    assert_eq!(tick_count(&fixture.tab), 1);
    visual_advance(fixture.visual, Duration::from_millis(1));
    assert_eq!(tick_count(&fixture.tab), 2);
}

struct FixtureWithVisual<'a> {
    tab: Rc<RefCell<TabState>>,
    view: Entity<PlayEngineView>,
    visual: &'a mut VisualTestContext,
}

fn open_existing<'a>(
    cx: &'a mut TestAppContext,
    tab: Rc<RefCell<TabState>>,
    options: OpenOptions,
) -> FixtureWithVisual<'a> {
    install(cx, options.dark);
    let view_access = access(Rc::clone(&tab));
    let (view, visual) = cx.add_window_view(move |_, cx| PlayEngineView::new(view_access, cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_resize(size(px(options.width), px(options.height)));
    for _ in 0..4 {
        draw(visual);
    }
    FixtureWithVisual { tab, view, visual }
}

fn tick_count(tab: &Rc<RefCell<TabState>>) -> usize {
    tab.borrow()
        .actions
        .iter()
        .filter(|action| matches!(action, PlayAction::Tick))
        .count()
}

fn visual_advance(visual: &mut VisualTestContext, duration: Duration) {
    visual.executor().advance_clock(duration);
    visual.run_until_parked();
    draw(visual);
}

#[gpui::test]
async fn old_clock_timer_is_ignored_after_a_new_game_session(cx: &mut TestAppContext) {
    let tab = Rc::new(RefCell::new(TabState::new(Some(running_game()))));
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    let mut next = running_game();
    next.session = PlaySessionId::new(2);
    if let PlayScreen::Game(game) = &mut next.screen {
        game.next_clock_change = Some(Millis(1000));
    }
    tab.borrow_mut().snapshot = Some(next);
    fixture
        .view
        .update(fixture.visual, |view, cx| view.reload(cx));
    draw(fixture.visual);
    visual_advance(fixture.visual, Duration::from_millis(100));
    assert_eq!(tick_count(&tab), 0);
}

#[gpui::test]
async fn keyboard_f_flips_the_board_and_is_ignored_in_setup(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.simulate_keystrokes("f");
    draw(visual);
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.simulate_keystrokes("f");
    draw(visual);
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
}

#[gpui::test]
async fn action_error_is_shown_and_can_be_dismissed(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    click(visual, "play-takeback");
    let tree = a11y(visual);
    assert_contains(&tree, &["The game is already over.", "Dismiss"]);
    click(visual, "play-action-error-dismiss");
    assert!(visual.debug_bounds("play-action-error").is_none());
}

#[gpui::test]
async fn setup_tab_order_reaches_all_controls_with_roles_and_labels(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "\"role\": \"TextInput\"",
            "\"role\": \"Button\"",
            "\"role\": \"CheckBox\"",
            "\"role\": \"Heading\"",
            "Name of the first side",
            "Name of the second side",
            "Base time of the first clock in minutes",
            "Different clocks",
            "Random colours",
            "Start game",
        ],
    );
    let mut seen = BTreeSet::new();
    visual.update(|window, cx| {
        let focus = fixture.view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        for _ in 0..40 {
            window.focus_next(cx);
            if let Some(focused) = window.focused(cx) {
                seen.insert(format!("{focused:?}"));
            }
        }
    });
    assert!(seen.len() >= 20, "visited only {} stops", seen.len());
}

#[gpui::test]
async fn game_tab_order_reaches_board_and_buttons(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["\"role\": \"Button\"", "Chess board"]);
    let mut seen = BTreeSet::new();
    visual.update(|window, cx| {
        for _ in 0..12 {
            window.focus_next(cx);
            if let Some(focused) = window.focused(cx) {
                seen.insert(format!("{focused:?}"));
            }
        }
    });
    assert!(seen.len() >= 5, "visited only {} stops", seen.len());
}

#[gpui::test]
async fn layout_and_command_helpers_cover_all_sizes_and_commands(_cx: &mut TestAppContext) {
    let theme = Theme::default();
    for (width, height, stacked, narrow, expected) in [
        (700.0, 600.0, false, true, 458.0),
        (640.0, 480.0, false, true, 344.0),
        (900.0, 600.0, false, true, 464.0),
        (1280.0, 820.0, false, false, 676.0),
        (1920.0, 1080.0, false, false, 936.0),
        (700.0, 820.0, true, false, 676.0),
    ] {
        let layout = BoardLayout::for_size(width, height);
        assert_eq!(layout.stacked, stacked, "{width}x{height}");
        assert_eq!(layout.narrow, narrow, "{width}x{height}");
        let actual = board_side_for(&layout, &theme);
        assert!((actual - expected).abs() < 0.1, "{actual} vs {expected}");
        let smaller = width.min(height);
        assert!(actual >= smaller * 0.55 - 0.1, "{width}x{height}: {actual}");
    }
    let setup = default_setup();
    assert!(command_enabled(CommandId::StartGame, Some(&setup)));
    assert!(command_enabled(CommandId::InstallEngine, Some(&setup)));
    assert!(!command_enabled(CommandId::Flip, Some(&setup)));
    assert!(!command_enabled(CommandId::CancelStart, Some(&setup)));
    assert_eq!(command_key(CommandId::Flip), "F");
    assert_eq!(
        command_name(CommandId::StartGame, Language::English),
        "Start game"
    );
    assert_eq!(
        command_name(CommandId::StartGame, Language::German),
        "Partie starten"
    );
    let starting = PlaySnapshot {
        session: PlaySessionId::new(1),
        screen: PlayScreen::Starting,
        engines: Vec::new(),
    };
    assert!(command_enabled(CommandId::CancelStart, Some(&starting)));
    assert!(!command_enabled(CommandId::StartGame, Some(&starting)));
    let game = running_game();
    for id in [
        CommandId::Flip,
        CommandId::TakeBack,
        CommandId::Resign,
        CommandId::Abort,
        CommandId::OfferDraw,
    ] {
        assert!(command_enabled(id, Some(&game)), "{id:?}");
    }
    assert!(!command_enabled(CommandId::CancelPremove, Some(&game)));
    assert!(!command_enabled(CommandId::AcceptDraw, Some(&game)));
    assert!(!command_enabled(CommandId::ClaimDraw, Some(&game)));
    let mut claim = running_game();
    if let PlayScreen::Game(item) = &mut claim.screen {
        item.claimable_draw = Some(DrawReason::ThreefoldRepetition);
        item.draw_offer = Some(Color::White);
        item.can_offer_draw = false;
    }
    assert!(command_enabled(CommandId::ClaimDraw, Some(&claim)));
    assert!(command_enabled(CommandId::AcceptDraw, Some(&claim)));
    assert!(!command_enabled(CommandId::OfferDraw, Some(&claim)));
    let over = finished_game(GameResult::Draw(DrawReason::Agreement));
    assert!(command_enabled(CommandId::Analyse, Some(&over)));
    assert!(command_enabled(CommandId::PlayAgain, Some(&over)));
    assert!(!command_enabled(CommandId::Resign, Some(&over)));
    assert!(!command_enabled(CommandId::Flip, None));
}

#[gpui::test]
async fn responsive_layout_keeps_board_priority_and_narrow_panel_at_short_height(
    cx: &mut TestAppContext,
) {
    for (width, height) in [
        (700.0, 600.0),
        (640.0, 480.0),
        (900.0, 600.0),
        (1280.0, 820.0),
        (1920.0, 1080.0),
    ] {
        let (_fixture, visual) = open(
            cx,
            Some(running_game()),
            OpenOptions {
                dark: false,
                width,
                height,
            },
        );
        let board = bounds(visual, "enter-move-hit");
        let side = f32::from(board.size.width);
        let smaller = width.min(height);
        assert!(
            side >= smaller * 0.55 - 0.2,
            "{width}x{height}: board {side} < {}",
            smaller * 0.55
        );
        assert!(visual.debug_bounds("play-moves-box").is_some());
        if height < 700.0 {
            assert!(
                visual.debug_bounds("play-game-narrow").is_some(),
                "{width}x{height} should use narrow right panel"
            );
            let panel = bounds(visual, "play-panel");
            assert!(panel.origin.x > board.origin.x, "{width}x{height}");
        }
    }
    let (_fixture, visual) = open(
        cx,
        Some(running_game()),
        OpenOptions {
            dark: false,
            width: 700.0,
            height: 820.0,
        },
    );
    assert!(visual.debug_bounds("play-game-stacked").is_some());
    let board = bounds(visual, "enter-move-hit");
    assert!(f32::from(board.size.width) >= 700.0 * 0.55 - 0.2);
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    assert!(visual.debug_bounds("play-game-wide").is_some());
}

#[test]
fn setup_form_edit_and_error_helpers_cover_every_branch() {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetColours(ColourChoice::FirstBlack));
    assert_eq!(form.colours, ColourChoice::FirstBlack);
    form.apply(SetupEdit::SetSideName(SideSlot::Second, "Bob".into()));
    form.apply(SetupEdit::SetClockMode(
        SideSlot::First,
        ClockMode::Unlimited,
    ));
    form.apply(SetupEdit::SetClockInitial(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetClockIncrement(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetStrengthValue(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::UsePerson(SideSlot::First));
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetFen("ignored".into()));
    form.apply(SetupEdit::SetBookPath("ignored".into()));
    form.apply(SetupEdit::SetBookMaxPlies("ignored".into()));
    assert_eq!(form.second.name, "Bob");
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/a")),
    });
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/b")),
    });
    let PlayerForm::Engine {
        binary, strength, ..
    } = &form.first.player
    else {
        panic!("engine expected");
    };
    assert_eq!(
        binary.as_ref().map(|item| item.path.as_path()),
        Some(std::path::Path::new("/b"))
    );
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert_eq!(
        field_error(&form, SetupField::FirstPlayer),
        Some(SetupProblem::ZeroStrength)
    );
    assert!(form.setup("2026.12.30".into()).is_err());
    assert!(form.settings().is_none());
    for field in [
        SetupField::FirstPlayer,
        SetupField::SecondPlayer,
        SetupField::FirstClock,
        SetupField::SecondClock,
        SetupField::StartPosition,
        SetupField::OpeningBook,
        SetupField::Date,
    ] {
        let error = SetupError {
            field,
            problem: SetupProblem::NameTooLong,
        };
        assert!(!setup_error_text(Language::English, &error).is_empty());
        assert!(!setup_error_text(Language::German, &error).is_empty());
    }
    for problem in [
        SetupProblem::EngineNotInstalled,
        SetupProblem::NameTooLong,
        SetupProblem::ControlCharacter,
        SetupProblem::EmptyEnginePath,
        SetupProblem::InvalidOption,
        SetupProblem::ZeroStrength,
        SetupProblem::NotANumber,
        SetupProblem::NumberTooLarge,
        SetupProblem::InvalidClock(kingfisher_app::play_engine::ClockError::InvalidControl),
        SetupProblem::InvalidFen,
        SetupProblem::Chess960OutOfRange,
        SetupProblem::EmptyDate,
        SetupProblem::EmptyBookPath,
        SetupProblem::UnsupportedBookFormat,
        SetupProblem::ZeroMaxPlies,
        SetupProblem::MissingOpeningBook,
        SetupProblem::BookDoesNotDefineStart,
        SetupProblem::BookIsStartOnly,
        SetupProblem::ClockRequiredForTimeControl,
    ] {
        assert!(!setup_problem_text(Language::English, &problem).is_empty());
        assert!(!setup_problem_text(Language::German, &problem).is_empty());
    }
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/a")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert_eq!(
        field_error(&form, SetupField::FirstPlayer),
        Some(SetupProblem::ZeroStrength)
    );
}

#[test]
fn error_translation_covers_play_errors_failures_and_results() {
    use kingfisher_app::play_engine::{
        BookError, BookFault, DrawReason, EngineFailure, PlayError, SetupError,
    };
    use kingfisher_app::run_engine::OptionRejection;
    let path = std::path::PathBuf::from("book.bin");
    let failures = vec![
        EngineFailure::NoMove,
        EngineFailure::IllegalMove {
            text: "e2e5".into(),
        },
        EngineFailure::Engine(EngineError::NotFound(path.clone())),
        EngineFailure::Engine(EngineError::NotExecutable(path.clone())),
        EngineFailure::Engine(EngineError::NotAnEngine),
        EngineFailure::Engine(EngineError::Cancelled),
        EngineFailure::Engine(EngineError::Silent),
        EngineFailure::Engine(EngineError::Crashed {
            stderr: vec![],
            stdout: vec![],
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::WrongType,
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::OutOfRange,
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::InvalidChoice,
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::InvalidText,
        }),
        EngineFailure::Engine(EngineError::InvalidRequest),
        EngineFailure::Book(BookFault::Missing(path.clone())),
        EngineFailure::Book(BookFault::Empty(path.clone())),
        EngineFailure::Book(BookFault::Broken {
            path: path.clone(),
            entry: 2,
        }),
        EngineFailure::Book(BookFault::IllegalMove {
            path: path.clone(),
            entry: 3,
        }),
        EngineFailure::Book(BookFault::Unreadable(path.clone())),
        EngineFailure::Unavailable,
    ];
    for failure in &failures {
        for language in [Language::English, Language::German] {
            assert!(!engine_failure_text(language, failure).is_empty());
        }
    }
    let book_errors = vec![
        BookError::NotFound(path.clone()),
        BookError::Empty(path.clone()),
        BookError::BrokenEntry {
            path: path.clone(),
            entry: 1,
            problem: kingfisher_app::play_engine::BookEntryProblem::InvalidGame,
        },
        BookError::IllegalMove {
            path: path.clone(),
            entry: 2,
        },
        BookError::IsDirectory(path.clone()),
        BookError::NotAFile(path.clone()),
        BookError::PermissionDenied(path.clone()),
        BookError::Io {
            path: path.clone(),
            source: std::io::Error::other("x"),
        },
        BookError::NotUtf8(path.clone()),
        BookError::UnsupportedFormat(path.clone()),
        BookError::PolyglotSize {
            path: path.clone(),
            size: 17,
        },
        BookError::NotPolyglot(path.clone()),
        BookError::NoStartPosition(path),
    ];
    let setup_error = SetupError {
        field: SetupField::FirstPlayer,
        problem: SetupProblem::NameTooLong,
    };
    let errors = vec![
        PlayError::Setup(setup_error),
        PlayError::StartCancelled,
        PlayError::EngineStart {
            side: Color::White,
            source: EngineError::Silent,
        },
        PlayError::NotStarted,
        PlayError::AlreadyStarted,
        PlayError::GameOver,
        PlayError::NotPlayersTurn,
        PlayError::NotEngineTurn,
        PlayError::EnginePaused,
        PlayError::IllegalMove,
        PlayError::InvalidPremove,
        PlayError::PremoveNotAllowed,
        PlayError::NoPremove,
        PlayError::DrawOfferNotAllowed,
        PlayError::DrawOfferPending,
        PlayError::NoDrawOffer,
        PlayError::CannotAcceptOwnDrawOffer,
        PlayError::NothingToTakeBack,
        PlayError::TakebackOutOfRange {
            target: 1,
            moves: 2,
            minimum: 0,
        },
        PlayError::NotSideToMove { side: Color::White },
        PlayError::DrawNotClaimable,
        PlayError::NoEngineFailure,
        PlayError::History,
        PlayError::Clock(kingfisher_app::play_engine::ClockError::InvalidControl),
        PlayError::Edit(kingfisher_domain::edit_tree::EditError::RootNotRemovable),
    ];
    for error in &errors {
        let problem = play_error_problem(Language::English, error);
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        assert!(
            !play_error_problem(Language::German, error)
                .message
                .is_empty()
        );
    }
    for reason in [
        StartFailureReason::Setup(SetupProblem::NameTooLong),
        StartFailureReason::Book(BookFault::Broken {
            path: std::path::PathBuf::from("book.bin"),
            entry: 2,
        }),
        StartFailureReason::Engine {
            side: Color::Black,
            error: EngineError::Silent,
        },
    ] {
        for language in [Language::English, Language::German] {
            assert!(!setup_failure_text(language, &reason).is_empty());
        }
    }
    for book in book_errors {
        let error = PlayError::Book(book);
        assert!(
            !play_error_problem(Language::English, &error)
                .message
                .is_empty()
        );
        assert!(
            !play_error_problem(Language::German, &error)
                .message
                .is_empty()
        );
    }
    let results = [
        GameResult::WhiteWins(WinReason::Checkmate),
        GameResult::WhiteWins(WinReason::Timeout),
        GameResult::WhiteWins(WinReason::Resignation),
        GameResult::WhiteWins(WinReason::Abandonment),
        GameResult::BlackWins(WinReason::IllegalMove),
        GameResult::Draw(DrawReason::Stalemate),
        GameResult::Draw(DrawReason::InsufficientMaterial),
        GameResult::Draw(DrawReason::ThreefoldRepetition),
        GameResult::Draw(DrawReason::FivefoldRepetition),
        GameResult::Draw(DrawReason::FiftyMoveRule),
        GameResult::Draw(DrawReason::SeventyFiveMoveRule),
        GameResult::Draw(DrawReason::Agreement),
        GameResult::Draw(DrawReason::TimeoutCannotMate),
        GameResult::Aborted,
    ];
    for result in results {
        for language in [Language::English, Language::German] {
            assert!(!result_outcome_text(language, result).is_empty());
            assert!(!result_reason_text(language, result).is_empty());
        }
    }
    assert!(command_enabled(
        CommandId::CancelPremove,
        Some(&running_with_premove())
    ));
    assert!(command_enabled(
        CommandId::RestartEngine,
        Some(&paused_game())
    ));
}

fn running_with_premove() -> PlaySnapshot {
    let mut snapshot = running_game();
    let PlayScreen::Game(game) = &mut snapshot.screen else {
        panic!("game expected");
    };
    game.premove = Some("e7e5".parse().unwrap_or(shakmaty::uci::UciMove::Null));
    snapshot
}

fn paused_game() -> PlaySnapshot {
    let mut snapshot = active_game();
    let PlayScreen::Game(game) = &mut snapshot.screen else {
        panic!("game expected");
    };
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: Some(EngineFailure::Unavailable),
    };
    snapshot
}

#[test]
fn field_input_helpers_cover_names_values_and_edits() {
    assert_eq!(
        super::build_inputs::edit_for(FieldInput::Fen, "fen".into()),
        SetupEdit::SetFen("fen".into())
    );
    let _ = FieldInput::FirstName;
}

#[gpui::test]
async fn empty_view_clears_and_external_form_changes_sync_inputs(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None, OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Game unavailable"]);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetSideName(SideSlot::First, "External".into()));
    let next = setup_snapshot(form);
    fixture.tab.borrow_mut().snapshot = Some(next);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.inputs.text(FieldInput::FirstName, cx), "External");
        assert!(view.snapshot().is_some());
    });
    fixture.tab.borrow_mut().snapshot = None;
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    assert!(visual.debug_bounds("play-engine-empty").is_some());
}

#[gpui::test]
async fn setup_action_error_is_shown_dismissed_and_clock_errors_are_handled(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    click(visual, "play-colours-swap");
    let tree = a11y(visual);
    assert_contains(&tree, &["The game is already over.", "Dismiss"]);
    click(visual, "play-action-error-dismiss");
    assert!(visual.debug_bounds("play-action-error").is_none());
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    visual_advance(visual, Duration::from_millis(100));
    assert_eq!(tick_count(&fixture.tab), 1);
    assert!(visual.debug_bounds("play-action-error").is_none());
    fixture.tab.borrow_mut().error = Some(PlayError::IllegalMove);
    visual_advance(visual, Duration::from_millis(100));
    let tree = a11y(visual);
    assert_contains(&tree, &["That move is not legal.", "Try again."]);
    let (fixture, visual) = open(cx, Some(paused_game()), OpenOptions::default());
    visual_advance(visual, Duration::from_secs(5));
    assert_eq!(tick_count(&fixture.tab), 0);
}

#[gpui::test]
async fn game_shows_setting_up_thinking_no_clock_and_black_material(cx: &mut TestAppContext) {
    let mut game = base_game(GameState::SettingUp);
    game.white_clock = None;
    game.black_clock = None;
    game.material = MaterialPoints(-2);
    game.resign_side = None;
    let (_fixture, visual) = open(cx, Some(game_snapshot(1, game)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Getting ready…",
            "No clock",
            "+2",
            "Black leads by 2 points (+2)",
        ],
    );
    let mut game = base_game(GameState::EngineThinking {
        side: Color::White,
        paused: None,
    });
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.resign_side = Some(Color::Black);
    let (_fixture, visual) = open(cx, Some(game_snapshot(1, game)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Stockfish 17.1 is thinking…"]);
}

#[gpui::test]
async fn board_intents_outside_turns_are_ignored(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.handle_intent(
                &crate::enter_move::Intent::QueuePremove(crate::enter_move::Premove::new(
                    Square::E7,
                    Square::E5,
                    None,
                )),
                window,
                cx,
            );
            view.handle_intent(
                &crate::enter_move::Intent::DrawCircle {
                    square: Square::E4,
                    color: crate::draw_board::ShapeColor::Green,
                },
                window,
                cx,
            );
        });
    });
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::QueuePremove(_)))
    );
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.state = GameState::EngineThinking {
            side: Color::Black,
            paused: None,
        };
        game.premove_allowed = true;
        game.resign_side = Some(Color::White);
    }
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let mv = shakmaty::Move::Normal {
                role: shakmaty::Role::Pawn,
                from: Square::E2,
                capture: None,
                to: Square::E4,
                promotion: None,
            };
            view.handle_intent(&crate::enter_move::Intent::Move(mv), window, cx);
        });
    });
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::PlayMove(_)))
    );
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.state = GameState::EngineThinking {
            side: Color::Black,
            paused: None,
        };
        game.premove_allowed = false;
        game.resign_side = Some(Color::White);
    }
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.handle_intent(
                &crate::enter_move::Intent::QueuePremove(crate::enter_move::Premove::new(
                    Square::E7,
                    Square::E5,
                    None,
                )),
                window,
                cx,
            );
        });
    });
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::QueuePremove(_)))
    );
}

#[gpui::test]
async fn dismiss_and_press_keys_resign_without_open_dialog(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
}

#[test]
fn field_input_edits_cover_every_field() {
    let cases = [
        (
            FieldInput::FirstName,
            SetupEdit::SetSideName(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::FirstStrength,
            SetupEdit::SetStrengthValue(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::FirstClockInitial,
            SetupEdit::SetClockInitial(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::FirstClockIncrement,
            SetupEdit::SetClockIncrement(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::SecondName,
            SetupEdit::SetSideName(SideSlot::Second, "x".into()),
        ),
        (
            FieldInput::SecondStrength,
            SetupEdit::SetStrengthValue(SideSlot::Second, "x".into()),
        ),
        (
            FieldInput::SecondClockInitial,
            SetupEdit::SetClockInitial(SideSlot::Second, "x".into()),
        ),
        (
            FieldInput::SecondClockIncrement,
            SetupEdit::SetClockIncrement(SideSlot::Second, "x".into()),
        ),
        (FieldInput::Fen, SetupEdit::SetFen("x".into())),
        (FieldInput::BookPath, SetupEdit::SetBookPath("x".into())),
        (
            FieldInput::BookMaxPlies,
            SetupEdit::SetBookMaxPlies("x".into()),
        ),
    ];
    for (field, expected) in cases {
        assert_eq!(super::build_inputs::edit_for(field, "x".into()), expected);
    }
}

#[gpui::test]
async fn direct_view_paths_report_missing_states_and_skip_missing_moves(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None, OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_setup(
                &SetupView {
                    form: SetupForm::default(),
                    problems: Vec::new(),
                    failure: None,
                },
                &[],
                cx,
            );
            let _ = view.render_game(cx);
            view.sync_board(cx);
            view.focus_board(window, cx);
            let _ = view.render_move_row(0, cx);
        });
    });
    let next = active_game();
    fixture.tab.borrow_mut().snapshot = Some(next);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_setup(
                &SetupView {
                    form: SetupForm::default(),
                    problems: Vec::new(),
                    failure: None,
                },
                &[],
                cx,
            );
            let _ = view.render_game(cx);
            view.sync_board(cx);
            let _ = view.render_move_row(99, cx);
        });
    });
    let setup = default_setup();
    fixture.tab.borrow_mut().snapshot = Some(setup);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_game(cx);
            view.sync_board(cx);
            let _ = view.render_move_row(0, cx);
            view.open_dialog(ConfirmDialog::Resign, window, cx);
            view.open_dialog(ConfirmDialog::Resign, window, cx);
            view.confirm_dialog(window, cx);
            view.cancel_dialog(window, cx);
            view.cancel_dialog(window, cx);
            view.confirm_dialog(window, cx);
        });
    });
    fixture.tab.borrow_mut().snapshot = None;
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_setup(
                &SetupView {
                    form: SetupForm::default(),
                    problems: Vec::new(),
                    failure: None,
                },
                &[],
                cx,
            );
            let _ = view.render_game(cx);
            view.sync_board(cx);
            view.focus_board(window, cx);
            let _ = view.render_move_row(0, cx);
        });
    });
    for field in [
        SetupField::FirstPlayer,
        SetupField::SecondPlayer,
        SetupField::FirstClock,
        SetupField::SecondClock,
        SetupField::StartPosition,
        SetupField::OpeningBook,
        SetupField::Date,
    ] {
        assert!(!super::render_field_feedback::field_slug(field).is_empty());
    }
}

#[gpui::test]
async fn settle_and_resign_edge_cases_are_safe(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.cancel_dialog(window, cx);
            view.confirm_dialog(window, cx);
        });
    });
    assert!(fixture.tab.borrow().actions.is_empty());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.open_dialog(ConfirmDialog::Resign, window, cx)
        });
    });
    draw(visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.open_dialog(ConfirmDialog::Resign, window, cx)
        });
    });
    assert!(visual.debug_bounds("play-resign-dialog").is_some());
}

#[gpui::test]
async fn clock_due_handles_missing_sessions_screens_and_empty_tab(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None, OpenOptions::default());
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    let setup = default_setup();
    fixture.tab.borrow_mut().snapshot = Some(setup);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    let mut paused = paused_game();
    if let PlayScreen::Game(game) = &mut paused.screen {
        game.next_clock_change = None;
    }
    fixture.tab.borrow_mut().snapshot = Some(paused);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    let running = running_game();
    fixture.tab.borrow_mut().snapshot = Some(running);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(99), cx);
        });
    });
    assert_eq!(tick_count(&fixture.tab), 0);
    fixture.tab.borrow_mut().snapshot = None;
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
}

#[gpui::test]
async fn actions_cover_disabled_commands_none_snapshots_and_second_engine(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/missing")),
    });
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["This engine is not installed any more."]);
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    click(visual, "play-second-engine-1");
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.action_error.is_some())
    );
    fixture.tab.borrow_mut().snapshot = None;
    click(visual, "play-colours-swap");
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.execute_command(CommandId::StartGame, window, cx);
        });
    });
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.execute_command(CommandId::InstallEngine, window, cx);
            view.start_game(window, cx);
        });
    });
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PlayEvent::InstallEngine]
    );
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.execute_command(CommandId::StartGame, window, cx);
            view.start_game(window, cx);
            view.execute_command(CommandId::CancelPremove, window, cx);
        });
    });
    assert!(fixture.tab.borrow().actions.is_empty());
    fixture.tab.borrow_mut().snapshot = None;
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.start_game(window, cx));
    });
}

#[gpui::test]
async fn final_game_play_again_resets_move_list_and_input_text_covers_fields(
    cx: &mut TestAppContext,
) {
    let mut snap = running_game();
    if let PlayScreen::Game(game) = &mut snap.screen {
        game.state = GameState::Over(GameResult::WhiteWins(WinReason::Resignation));
        game.resign_side = None;
        game.next_clock_change = None;
    }
    let (fixture, visual) = open(cx, Some(snap), OpenOptions::default());
    click(visual, "play-play-again");
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    assert_eq!(snapshot.session, PlaySessionId::new(2));
    let tree = a11y(visual);
    assert_contains(&tree, &["No moves yet."]);
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    click(visual, "play-second-engine");
    click(visual, "play-second-strength-nodes");
    type_into(visual, "play-second-strength-wrap", "42");
    fixture.view.read_with(visual, |view, cx| {
        for field in [
            FieldInput::FirstName,
            FieldInput::FirstStrength,
            FieldInput::FirstClockInitial,
            FieldInput::FirstClockIncrement,
            FieldInput::SecondName,
            FieldInput::SecondStrength,
            FieldInput::SecondClockInitial,
            FieldInput::SecondClockIncrement,
            FieldInput::Fen,
            FieldInput::BookPath,
            FieldInput::BookMaxPlies,
        ] {
            let _ = view.inputs.text(field, cx);
        }
        let _ = view.focus_handle(cx);
    });
    click(visual, "play-different-clocks");
    type_into(visual, "play-first-clock-initial-wrap", "30");
    type_into(visual, "play-first-clock-increment-wrap", "1");
    type_into(visual, "play-second-clock-initial-wrap", "45");
    type_into(visual, "play-second-clock-increment-wrap", "3");
    let form = setup_form(&fixture);
    assert!(form.first.name.is_empty());
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "30".into(),
            increment_seconds: "1".into()
        }
    );
    assert_eq!(
        form.second.clock,
        ClockForm::Timed {
            initial_minutes: "45".into(),
            increment_seconds: "3".into()
        }
    );
}

#[gpui::test]
async fn missing_engine_error_is_shown_on_the_right_side(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/missing")),
    });
    form.apply(SetupEdit::SetSideName(SideSlot::Second, String::new()));
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["This engine is not installed any more."]);
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    assert!(visual.debug_bounds("play-failure-second-player").is_some());
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
}

#[gpui::test]
async fn starting_screen_cancels_and_start_failure_shows_at_field(cx: &mut TestAppContext) {
    let starting = PlaySnapshot {
        session: PlaySessionId::new(1),
        screen: PlayScreen::Starting,
        engines: engines(),
    };
    let (fixture, visual) = open(cx, Some(starting), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Starting the game…",
            "Preparing the board, engines and opening book.",
            "Cancel",
        ],
    );
    click(visual, "play-cancel-start");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::CancelStart))
    );
    assert!(visual.debug_bounds("play-setup").is_some());

    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/engines/stockfish")),
    });
    let mut snapshot = setup_snapshot(form);
    if let PlayScreen::Setup(view) = &mut snapshot.screen {
        view.failure = Some(StartFailure {
            field: SetupField::SecondPlayer,
            reason: StartFailureReason::Engine {
                side: Color::Black,
                error: EngineError::Silent,
            },
        });
    }
    let (_fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    assert!(visual.debug_bounds("play-failure-second-player").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["The Black engine could not start"]);
}

#[gpui::test]
async fn two_people_can_offer_accept_claim_draw_and_confirm_abort(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-offer-draw");
    assert!(visual.debug_bounds("play-draw-dialog").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["Offer a draw?", "Offer draw", "Cancel"]);
    click(visual, "play-draw-cancel");
    assert!(visual.debug_bounds("play-draw-dialog").is_none());
    click(visual, "play-offer-draw");
    click(visual, "play-draw-confirm");
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-offer-draw");
    click(visual, "play-draw-confirm");
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    let PlayScreen::Game(game) = snapshot.screen else {
        panic!("game expected");
    };
    assert_eq!(game.draw_offer, Some(Color::White));
    let tree = a11y(visual);
    assert_contains(&tree, &["White offered a draw.", "Accept draw"]);
    click(visual, "play-accept-draw");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::AcceptDraw))
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Draw", "Draw agreement"]);

    let mut claim = running_game();
    if let PlayScreen::Game(game) = &mut claim.screen {
        game.claimable_draw = Some(DrawReason::ThreefoldRepetition);
        game.can_offer_draw = false;
        game.abort_asks = true;
    }
    let (fixture, visual) = open(cx, Some(claim), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Claim draw (Threefold repetition)"]);
    click(visual, "play-claim-draw");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::ClaimDraw))
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Draw", "Threefold repetition"]);

    let mut abort = running_game();
    if let PlayScreen::Game(game) = &mut abort.screen {
        game.abort_asks = true;
    }
    let (fixture, visual) = open(cx, Some(abort), OpenOptions::default());
    click(visual, "play-abort");
    assert!(visual.debug_bounds("play-abort-dialog").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["Abort the game?", "Both sides have moved."]);
    click(visual, "play-abort-cancel");
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Abort))
    );
    click(visual, "play-abort");
    click(visual, "play-abort-confirm");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Abort))
    );
}

#[gpui::test]
async fn empty_player_names_show_translated_placeholders(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.white.name.clear();
        game.black.name = "   ".into();
    }
    let (_fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "White player",
            "Black player",
            "White player (Player)",
            "Black player (Player)",
        ],
    );
}

#[gpui::test]
async fn moves_are_paired_and_black_start_shows_ellipsis(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.moves = Arc::new(vec![
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "e5".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 2,
                san: "Nf3".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 2,
                san: "Nc6".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 3,
                san: "Bb5".into(),
            },
        ]);
    }
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["1... e5", "2. Nf3 Nc6", "3. Bb5", "Move 2. Nf3 Nc6"],
    );
    assert!(visual.debug_bounds("play-move-0").is_some());
    assert!(visual.debug_bounds("play-move-1").is_some());
    assert!(visual.debug_bounds("play-move-2").is_some());
    fixture.view.update(visual, |view, cx| {
        view.move_rows.push(MoveRow {
            number: 9,
            white: None,
            black: None,
        });
        let _ = view.render_move_row(3, cx);
    });
    let mut updated = fixture.tab.borrow().snapshot.clone().unwrap();
    if let PlayScreen::Game(game) = &mut updated.screen {
        game.moves = Arc::new(vec![
            MoveSnapshot {
                side: Color::White,
                number: 1,
                san: "e4".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "e5".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 2,
                san: "Nf3".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 2,
                san: "Nc6".into(),
            },
        ]);
    }
    fixture
        .view
        .update(visual, |view, cx| view.install_snapshot(&updated, cx));
    draw(visual);
}

#[gpui::test]
async fn clock_presets_shared_different_and_engine_strength_defaults(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Minutes",
            "Increment (seconds)",
            "1+0",
            "3+2",
            "5+0",
            "10+5",
            "15+10",
        ],
    );
    click(visual, "play-second-engine");
    let PlayerForm::Engine { strength, .. } = &setup_form(&fixture).second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert!(strength.value.is_empty());
    for (slug, minutes, increment) in [
        ("1-0", "1", "0"),
        ("3-2", "3", "2"),
        ("5-0", "5", "0"),
        ("10-5", "10", "5"),
        ("15-10", "15", "10"),
    ] {
        click(visual, &format!("play-clock-first-preset-{slug}"));
        let form = setup_form(&fixture);
        assert_eq!(
            form.first.clock,
            ClockForm::Timed {
                initial_minutes: minutes.into(),
                increment_seconds: increment.into()
            }
        );
        assert_eq!(form.second.clock, form.first.clock);
    }
    click(visual, "play-clock-first-preset-none");
    let form = setup_form(&fixture);
    assert_eq!(form.first.clock, ClockForm::Unlimited);
    assert_eq!(form.second.clock, ClockForm::Unlimited);
    let PlayerForm::Engine { strength, .. } = &form.second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    let tree = a11y(visual);
    assert_contains(&tree, &["Time per move (seconds)"]);
    click(visual, "play-second-person");
    click(visual, "play-second-engine");
    let PlayerForm::Engine { strength, .. } = &setup_form(&fixture).second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    click(visual, "play-different-clocks");
    click(visual, "play-clock-first-preset-3-2");
    click(visual, "play-clock-second-preset-5-0");
    let form = setup_form(&fixture);
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "3".into(),
            increment_seconds: "2".into()
        }
    );
    assert_eq!(
        form.second.clock,
        ClockForm::Timed {
            initial_minutes: "5".into(),
            increment_seconds: "0".into()
        }
    );
    assert!(
        visual
            .debug_bounds("play-clock-second-preset-none")
            .is_some()
    );
}

#[gpui::test]
async fn clock_tick_keeps_400_ply_notation_and_is_fast(cx: &mut TestAppContext) {
    let mut snapshot = running_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.moves = Arc::new(ply_moves(400));
        game.next_clock_change = Some(Millis(100));
        game.state = GameState::WhoseTurn(Color::White);
    }
    let mut tab = TabState::new(Some(snapshot));
    let mut text_step = 0;
    tab.tick = Some(Box::new(move |snapshot| {
        text_step += 1;
        if let PlayScreen::Game(game) = &mut snapshot.screen {
            if let Some(clock) = &mut game.white_clock {
                clock.text = format!("00:12.{text_step}");
            }
            game.next_clock_change = Some(Millis(100));
        }
    }));
    let tab = Rc::new(RefCell::new(tab));
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    draw(fixture.visual);
    let before_rows = fixture
        .view
        .read_with(fixture.visual, |view, _| view.move_rows.clone());
    let before_source = fixture
        .view
        .read_with(fixture.visual, |view, _| view.moves_source.clone());
    assert_eq!(before_rows.len(), 200);
    let started = std::time::Instant::now();
    fixture.visual.update(|_, cx| {
        for _ in 0..20 {
            fixture.view.update(cx, |view, cx| {
                view.clock_due(PlaySessionId::new(1), cx);
            });
        }
    });
    let per_tick = started.elapsed() / 20;
    eprintln!("play 400-ply clock tick took {per_tick:?}");
    // Coverage instrumentation inflates wall time; the notation cache assertions
    // below are the regression guard while normal runs stay well under 0.5 ms.
    assert!(
        per_tick < Duration::from_millis(5),
        "clock tick took {per_tick:?}"
    );
    let after_rows = fixture
        .view
        .read_with(fixture.visual, |view, _| view.move_rows.clone());
    assert_eq!(before_rows, after_rows);
    fixture.view.read_with(fixture.visual, |view, _| {
        assert!(std::sync::Arc::ptr_eq(
            view.moves_source.as_ref().unwrap(),
            before_source.as_ref().unwrap()
        ));
    });
    let clock = fixture.view.read_with(fixture.visual, |view, cx| {
        view.white_clock.read(cx).face().cloned()
    });
    assert_eq!(clock.unwrap().text, "00:12.20");
    visual_advance(fixture.visual, Duration::from_millis(100));
    assert_eq!(tick_count(&tab), 21);
}

fn ply_moves(count: usize) -> Vec<MoveSnapshot> {
    (0..count)
        .map(|index| MoveSnapshot {
            side: if index % 2 == 0 {
                Color::White
            } else {
                Color::Black
            },
            number: (index / 2 + 1) as u32,
            san: "Nf3".into(),
        })
        .collect()
}

#[gpui::test]
async fn opening_search_suggests_caps_results_and_sets_fen_start_proposal(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Opening", "Starting position"]);
    type_into(visual, "play-opening-wrap", "sicilian");
    let count = fixture
        .view
        .read_with(visual, |view, _| view.opening.results.len());
    assert_eq!(count, 8);
    let tree = a11y(visual);
    assert_contains(&tree, &["Sicilian Defense"]);
    type_into(visual, "play-opening-wrap", "bongcloud");
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "bongcloud");
    });
    let tree = a11y(visual);
    assert_contains(&tree, &["Bongcloud Attack"]);
    type_into(visual, "play-opening-wrap", "");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    type_into(visual, "play-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
    visual.simulate_keystrokes("up");
    draw(visual);
    let last = fixture
        .view
        .read_with(visual, |view, _| view.opening.results.len() - 1);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(last)
    );
    visual.simulate_keystrokes("down");
    draw(visual);
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    let form = setup_form(&fixture);
    let StartForm::Fen(fen) = &form.start else {
        panic!("opening must set a FEN start");
    };
    assert!(form.problems().is_empty());
    let parsed: shakmaty::fen::Fen = fen.parse().expect("valid FEN");
    let position = parsed
        .into_position::<Chess>(shakmaty::CastlingMode::Standard)
        .expect("legal position");
    assert_eq!(
        kingfisher_domain::name_opening::find_opening(&position).map(|opening| opening.name),
        Some("Bongcloud Attack")
    );
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "Bongcloud Attack");
        assert_eq!(view.inputs.text(FieldInput::Fen, cx), *fen);
    });
    assert_eq!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .filter(|action| matches!(action, PlayAction::EditSetup(SetupEdit::UseOpening(_))))
            .count(),
        1
    );
    assert!(setup_view(&fixture).problems.is_empty());
}

#[gpui::test]
async fn opening_search_escape_closes_and_click_sets_position(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    type_into(visual, "play-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("up");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "bongcloud");
    });
    for key in ["down", "up", "enter"] {
        visual.simulate_keystrokes(key);
        draw(visual);
    }
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
    type_into(visual, "play-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_some());
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
    fixture
        .view
        .update(visual, |view, cx| view.choose_opening(999, cx));
    assert!(visual.debug_bounds("play-opening-options").is_some());
    let option = bounds(visual, "play-opening-option-0");
    click_point(visual, option.center());
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert!(matches!(setup_form(&fixture).start, StartForm::Fen(_)));
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, cx| view.opening.input.read(cx).text()),
        "Bongcloud Attack"
    );
}

#[gpui::test]
async fn opening_search_labels_are_translated(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|_, cx| Language::German.apply(cx));
    fixture.view.update(visual, |_, cx| cx.notify());
    draw(visual);
    let tree = a11y(visual);
    assert_contains(&tree, &["Eröffnung"]);
}

#[gpui::test]
async fn opening_option_falls_back_to_the_suggestion_name(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    fixture.view.update(visual, |view, cx| {
        view.opening.results = vec![kingfisher_domain::name_opening::OpeningSuggestion {
            name: "Custom Opening",
            position: shakmaty::Setup::default(),
        }];
        view.opening.open = true;
        view.opening.selected = None;
        cx.notify();
    });
    draw(visual);
    assert_contains(&a11y(visual), &["Custom Opening"]);
}
