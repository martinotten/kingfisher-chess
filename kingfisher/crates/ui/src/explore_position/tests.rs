#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "each test drives several real key and mouse interactions in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    Entity, Focusable, KeyDownEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, px,
    size,
};
use kingfisher_app::explore_position::ExplorePositionError;
use kingfisher_app::explore_position::{
    ExploreGame, ExploreGameId, ExplorePositionRequest, ExplorePositionState, MoveStats,
    PositionStats,
};
use kingfisher_app::filter_games::GameFilter;
use kingfisher_domain::game_tree::Outcome;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move};

use super::{ExploreAccess, ExplorePositionEvent, ExplorePositionView, UPDATE_DELAY};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

struct Fixture {
    view: Entity<ExplorePositionView>,
    state: Rc<RefCell<ExplorePositionState>>,
    events: Rc<RefCell<Vec<ExplorePositionEvent>>>,
}

fn move_from_uci(position: &Chess, uci: &str) -> Move {
    let parsed: UciMove = uci.parse().unwrap();
    parsed.to_move(position).unwrap()
}

fn move_stats(mv: Move, games: u64, white: u64, draws: u64, black: u64) -> MoveStats {
    MoveStats {
        chess_move: mv,
        san: "e4".into(),
        games,
        white_wins: white,
        draws,
        black_wins: black,
        average_rating: Some(2450.0),
        last_year: Some(2024),
    }
}

fn stats() -> PositionStats {
    let position = Chess::new();
    let e4 = move_from_uci(&position, "e2e4");
    let d4 = move_from_uci(&position, "d2d4");
    PositionStats {
        total: 20,
        moves: vec![move_stats(e4, 12, 6, 4, 2), move_stats(d4, 8, 3, 3, 2)],
    }
}

fn request() -> ExplorePositionRequest {
    ExplorePositionRequest {
        database: PathBuf::from("/tmp/games.duckdb"),
        position: Chess::new(),
        filter: GameFilter::default(),
    }
}

fn game_row(id: u64) -> ExploreGame {
    ExploreGame {
        id: ExploreGameId(id),
        white: Some(format!("White {id}")),
        white_rating: Some(2500),
        black: Some(format!("Black {id}")),
        black_rating: Some(2400),
        date: Some("2024.01.01".into()),
        result: Outcome::WhiteWins,
        ply_count: 20,
        matched_ply: Some(0),
    }
}

fn ready_state() -> ExplorePositionState {
    let mut state = ExplorePositionState::new();
    let (generation, _) = state.begin(request());
    assert!(state.finish(generation, Ok(stats())));
    state.set_games(vec![game_row(1), game_row(2)]);
    state
}

fn open(
    cx: &mut TestAppContext,
    initial: ExplorePositionState,
) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let state = Rc::new(RefCell::new(initial));
    let reader = Rc::clone(&state);
    let access = ExploreAccess::new(move |_| Some(reader.borrow().clone()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ExplorePositionView::new(access, cx);
        view.set_event_handler(move |event, _| sink.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
    visual.simulate_resize(size(px(420.0), px(700.0)));
    visual.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    (
        Fixture {
            view,
            state,
            events,
        },
        visual,
    )
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

#[gpui::test]
async fn moves_games_click_and_keyboard_work_in_a_narrow_panel(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let panel = visual
        .debug_bounds("explore-position-panel")
        .expect("panel");
    assert!(panel.size.width <= px(420.0));
    let first = visual.debug_bounds("explore-move-0").expect("first move");
    visual.simulate_click(first.center(), Modifiers::none());
    let e4 = move_from_uci(&Chess::new(), "e2e4");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::PlayMove(e4))
    );

    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            window.focus(&view.moves_focus, cx);
        });
    });
    visual.simulate_keystrokes("down enter");
    let d4 = move_from_uci(&Chess::new(), "d2d4");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::PlayMove(d4))
    );

    let game = visual.debug_bounds("explore-game-1").expect("game row");
    visual.simulate_click(game.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::OpenGame {
            id: ExploreGameId(2),
            matched_ply: Some(0),
        })
    );
    draw(visual);
    assert!(visual.debug_bounds("explore-games").is_some());
    let _ = fixture;
}

#[gpui::test]
async fn old_numbers_stay_dimmed_until_the_new_result_arrives(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let old = fixture.state.borrow().stats().cloned().unwrap();
    let (generation, _) = fixture.state.borrow_mut().begin(request());
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    let shown = fixture
        .view
        .read_with(visual, |view, _| view.displayed_state().cloned())
        .unwrap();
    assert!(shown.is_stale());
    assert_eq!(shown.visible_stats(), Some(&old));

    let new_stats = PositionStats {
        total: 3,
        moves: Vec::new(),
    };
    assert!(
        fixture
            .state
            .borrow_mut()
            .finish(generation, Ok(new_stats.clone()))
    );
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    let still_old = fixture
        .view
        .read_with(visual, |view, _| view.displayed_state().cloned())
        .unwrap();
    assert!(
        still_old.is_stale(),
        "cooldown keeps the old numbers briefly"
    );
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    let fresh = fixture
        .view
        .read_with(visual, |view, _| view.displayed_state().cloned())
        .unwrap();
    assert!(!fresh.is_stale());
    assert_eq!(fresh.stats(), Some(&new_stats));
    draw(visual);
}

#[gpui::test]
async fn empty_working_and_error_states_are_visible(cx: &mut TestAppContext) {
    let state = ExplorePositionState::new();
    let (fixture, visual) = open(cx, state);
    assert!(visual.debug_bounds("explore-empty").is_some());

    let (generation, _) = fixture.state.borrow_mut().begin(request());
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    draw(visual);
    assert!(visual.debug_bounds("explore-working").is_some());
    assert!(visual.debug_bounds("explore-cancel").is_some());

    assert!(fixture.state.borrow_mut().finish(
        generation,
        Err(kingfisher_app::explore_position::ExplorePositionError::Cancelled)
    ));
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    draw(visual);
    assert!(visual.debug_bounds("explore-error").is_some());
    let dismiss = visual
        .debug_bounds("explore-error-dismiss")
        .expect("dismiss");
    visual.simulate_click(dismiss.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::DismissError)
    );
}

fn refresh(fixture: &Fixture, visual: &mut VisualTestContext) {
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    draw(visual);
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

fn press_panel_key(
    fixture: &Fixture,
    visual: &mut VisualTestContext,
    handler: fn(
        &mut super::ExplorePositionView,
        &KeyDownEvent,
        &mut gpui::Window,
        &mut gpui::Context<super::ExplorePositionView>,
    ),
    key: &str,
) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| handler(view, &event, window, cx));
    });
}

#[gpui::test]
async fn explore_position_keys_focus_and_state_helpers_work(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    for key in ["down", "up", "home", "end", "enter", "other"] {
        press_panel_key(
            &fixture,
            visual,
            |view, event, window, cx| {
                view.on_panel_key(event, window, cx);
            },
            key,
        );
    }
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ExplorePositionEvent::PlayMove(_))
    ));
    for key in ["down", "up", "home", "end", "enter", "other"] {
        press_panel_key(
            &fixture,
            visual,
            |view, event, window, cx| {
                view.on_games_key(event, window, cx);
            },
            key,
        );
    }
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ExplorePositionEvent::OpenGame {
            id: ExploreGameId(2),
            ..
        })
    ));
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| {
            assert_eq!(view.active_move(), 1);
            let _ = view.focus_handle(cx);
            assert!(
                super::ExplorePositionView::error_problem(
                    Language::English,
                    &ExplorePositionState::new()
                )
                .is_none()
            );
        });
    });

    let mut empty = ExplorePositionState::new();
    let (generation, _) = empty.begin(request());
    empty.finish(generation, Err(ExplorePositionError::Cancelled));
    let (empty_fixture, visual) = open(cx, empty);
    for key in ["down", "up", "home", "end", "enter", "other"] {
        press_panel_key(
            &empty_fixture,
            visual,
            |view, event, window, cx| {
                view.on_panel_key(event, window, cx);
            },
            key,
        );
        press_panel_key(
            &empty_fixture,
            visual,
            |view, event, window, cx| {
                view.on_games_key(event, window, cx);
            },
            key,
        );
    }
    visual.update(|_, cx| {
        empty_fixture.view.update(cx, |view, _cx| {
            assert!(
                super::ExplorePositionView::error_problem(
                    Language::English,
                    view.displayed_state().expect("displayed")
                )
                .is_some()
            );
        });
    });
}

#[gpui::test]
async fn explore_position_refresh_clear_working_cancel_and_stale_rows(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| view.refresh(cx));
    });
    let (generation, _) = fixture.state.borrow_mut().begin(request());
    refresh(&fixture, visual);
    let cancel = visual
        .debug_bounds("explore-cancel")
        .expect("cancel running");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::Cancel)
    );
    fixture
        .state
        .borrow_mut()
        .finish(generation, Ok(PositionStats::default()));
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    draw(visual);

    let mut unknown = game_row(1);
    unknown.white = None;
    unknown.black = None;
    unknown.result = Outcome::BlackWins;
    let mut unknown_draw = game_row(2);
    unknown_draw.result = Outcome::Draw;
    let mut unknown_star = game_row(3);
    unknown_star.result = Outcome::Unknown;
    let mut state = ExplorePositionState::new();
    let (generation, _) = state.begin(request());
    let mut stats = stats();
    stats.moves[0].average_rating = None;
    stats.moves[0].last_year = None;
    state.finish(generation, Ok(stats));
    state.set_games(vec![unknown, unknown_draw, unknown_star]);
    let (_fixture, visual) = open(cx, state);
    draw(visual);
    assert!(visual.debug_bounds("explore-game-2").is_some());

    let (view, visual) =
        cx.add_window_view(|_, cx| ExplorePositionView::new(ExploreAccess::new(|_| None), cx));
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.refresh(cx);
            let language = Language::English;
            let theme = crate::apply_theme::Theme::current(cx);
            let _ = view.render_moves(language, theme, cx);
            view.on_panel_key(&key_event("enter"), window, cx);
        });
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
}

#[gpui::test]
async fn explore_position_refresh_none_finishes_empty_cooldown_and_clears(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let slot = Rc::new(RefCell::new(Some(ready_state())));
    let reader = Rc::clone(&slot);
    let access = ExploreAccess::new(move |_| reader.borrow().clone());
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = ExplorePositionView::new(access, cx);
        view.set_event_handler(move |event, _| sink.borrow_mut().push(event));
        view
    });
    visual.simulate_resize(size(px(420.0), px(700.0)));
    draw(visual);

    let mut changed = slot.borrow().clone().expect("state");
    changed.set_games(vec![game_row(2)]);
    *slot.borrow_mut() = Some(changed);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.refresh(cx));
    });
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    *slot.borrow_mut() = None;
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.refresh(cx));
    });
    draw(visual);

    let (empty_view, visual) =
        cx.add_window_view(|_, cx| ExplorePositionView::new(ExploreAccess::new(|_| None), cx));
    visual.update(|_, cx| {
        empty_view.update(cx, |view, cx| {
            view.emit(ExplorePositionEvent::Cancel, cx);
            assert!(view.displayed_state().is_none());
            assert_eq!(view.active_move(), 0);
            let _ = view.focus_handle(cx);
        });
    });
    let _ = events;
}
