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
        PlayAction::Analyse => {
            if let PlayScreen::Game(game) = &snapshot.screen
                && matches!(game.state, GameState::Over(_))
            {
                let form = SetupForm::default();
                snapshot.screen = PlayScreen::Setup(SetupView {
                    problems: form.problems_with(&snapshot.engines),
                    form,
                    failure: None,
                });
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

fn aria_selected(visual: &mut VisualTestContext, id: &str) -> Option<bool> {
    let tree = a11y(visual);
    let value: serde_json::Value = serde_json::from_str(&tree).ok()?;
    let nodes = value.get("nodes")?.as_object()?;
    for node in nodes.values() {
        let element = node
            .get("element_id")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if element.contains(&format!("\"{id}\"")) {
            return node.get("aria")?.get("selected")?.as_bool();
        }
    }
    None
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

fn focused_is_board(view: &Entity<PlayEngineView>, visual: &mut VisualTestContext) -> bool {
    visual.update(|window, cx| {
        let handle = view.read(cx).board_focus_handle(cx);
        window.focused(cx).is_some_and(|focused| focused == handle)
    })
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

mod check_layout;
mod edit_setup_screen;
mod play_game;
mod run_clock;
mod show_dialogs;
mod show_translations;
