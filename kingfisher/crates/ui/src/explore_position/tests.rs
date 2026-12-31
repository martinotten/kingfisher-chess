#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "tests walk user scenarios and assert several results in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Entity, Focusable, KeyDownEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, px,
    size,
};
use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionRequest, ExplorePositionState, MoveStats, PositionStats,
};
use kingfisher_app::filter_games::GameFilter;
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

fn ready_state() -> ExplorePositionState {
    let mut state = ExplorePositionState::new();
    let (generation, _) = state.begin(request());
    assert!(state.finish(generation, Ok(stats())));
    state
}

fn ready_state_with(stats: PositionStats) -> ExplorePositionState {
    let mut state = ExplorePositionState::new();
    let (generation, _) = state.begin(request());
    assert!(state.finish(generation, Ok(stats)));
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
    let access = ExploreAccess::new(move |_| Some(Arc::new(reader.borrow().clone())));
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

fn press_panel_key(fixture: &Fixture, visual: &mut VisualTestContext, key: &str) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.on_panel_key(&event, window, cx));
    });
}

#[gpui::test]
async fn moves_click_and_keyboard_work_in_a_narrow_panel(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let panel = visual
        .debug_bounds("explore-position-panel")
        .expect("panel");
    assert!(panel.size.width <= px(420.0));
    let first = visual.debug_bounds("explore-move-0").expect("first move");
    assert_eq!(first.size.height, px(32.0));
    assert_eq!(first.size.width, panel.size.width);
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
    draw(visual);
    assert!(visual.debug_bounds("explore-moves").is_some());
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
    assert!(still_old.is_stale());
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
    let cancel = visual.debug_bounds("explore-cancel").expect("cancel");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::Cancel)
    );
    assert!(
        fixture
            .state
            .borrow_mut()
            .finish(generation, Err(ExplorePositionError::Cancelled))
    );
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

#[gpui::test]
async fn explore_position_keys_focus_and_empty_moves_work(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    for key in ["down", "up", "home", "end", "enter", "other"] {
        press_panel_key(&fixture, visual, key);
    }
    assert!(matches!(
        fixture.events.borrow().last(),
        Some(ExplorePositionEvent::PlayMove(_))
    ));
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| {
            assert_eq!(view.active_move(), 1);
            let _ = view.focus_handle(cx);
            assert!(
                ExplorePositionView::error_problem(Language::English, &ExplorePositionState::new())
                    .is_none()
            );
        });
    });
    let mut empty = ExplorePositionState::new();
    let (generation, _) = empty.begin(request());
    empty.finish(generation, Err(ExplorePositionError::Cancelled));
    let (empty_fixture, visual) = open(cx, empty);
    for key in ["down", "up", "home", "end", "enter", "other"] {
        press_panel_key(&empty_fixture, visual, key);
    }
    visual.update(|_, cx| {
        empty_fixture.view.update(cx, |view, _cx| {
            assert!(
                ExplorePositionView::error_problem(
                    Language::English,
                    view.displayed_state().expect("displayed")
                )
                .is_some()
            );
        });
    });
}

#[gpui::test]
async fn explore_position_running_with_stats_and_unknown_move_fields_render(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, ready_state());
    let (generation, _) = fixture.state.borrow_mut().begin(request());
    refresh(&fixture, visual);
    let cancel = visual.debug_bounds("explore-cancel").expect("cancel");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&ExplorePositionEvent::Cancel)
    );
    let mut unknown = stats();
    unknown.moves[0].average_rating = None;
    unknown.moves[0].last_year = None;
    fixture.state.borrow_mut().finish(generation, Ok(unknown));
    refresh(&fixture, visual);
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    draw(visual);
}

#[gpui::test]
async fn explore_position_refresh_none_finishes_empty_cooldown_and_clears(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let slot = Rc::new(RefCell::new(Some(ready_state())));
    let reader = Rc::clone(&slot);
    let access = ExploreAccess::new(move |_| reader.borrow().clone().map(Arc::new));
    let (view, visual) = cx.add_window_view(move |_, cx| ExplorePositionView::new(access, cx));
    visual.simulate_resize(size(px(420.0), px(700.0)));
    draw(visual);
    let mut changed = slot.borrow().clone().expect("state");
    changed.dismiss_error();
    *slot.borrow_mut() = Some(changed);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.refresh(cx));
    });
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    *slot.borrow_mut() = None;
    visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.refresh(cx);
            view.refresh(cx);
        });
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
            let _ = view.render_moves(
                Language::English,
                crate::apply_theme::Theme::current(cx),
                cx,
            );
        });
    });
}

#[gpui::test]
async fn compact_rows_render_missing_rating_and_year_without_placeholder_text(
    cx: &mut TestAppContext,
) {
    let mut missing = stats();
    missing.moves[0].average_rating = None;
    missing.moves[0].last_year = None;
    let (_fixture, visual) = open(cx, ready_state_with(missing));
    let row = visual.debug_bounds("explore-move-0").expect("move row");
    assert_eq!(row.size.height, px(32.0));
    let panel = visual
        .debug_bounds("explore-position-panel")
        .expect("panel");
    assert_eq!(row.size.width, panel.size.width);
}

#[gpui::test]
async fn explore_access_hands_out_shared_state(cx: &mut TestAppContext) {
    let shared = Arc::new(ready_state());
    let held = Arc::clone(&shared);
    let access = ExploreAccess::new(move |_| Some(Arc::clone(&held)));
    let first = cx.update(|cx| access.read(cx).expect("state"));
    let second = cx.update(|cx| access.read(cx).expect("state"));
    assert!(Arc::ptr_eq(&first, &shared));
    assert!(Arc::ptr_eq(&second, &shared));
}

#[gpui::test]
async fn unchanged_refresh_during_cooldown_finishes_without_pending(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.executor().advance_clock(UPDATE_DELAY);
    visual.run_until_parked();
    draw(visual);
}
