#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "each test drives several real key and mouse interactions in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, ListOffset, Modifiers, TestAppContext, VisualTestContext, px};
use kingfisher_app::filter_games::{GameFilter, PlayerColour, PlayerFilter, RatingRange};
use kingfisher_app::find_games::{
    FindGamesRequest, FindGamesResult, FindGamesState, FindGamesTab, FindGamesUpdate, GameCursor,
    GameId, GameRow, GameSort, ListPlayersRequest, ListTournamentsRequest, PlayerCursor,
    PlayerPage, PlayerRow, SortDirection, TournamentCursor, TournamentPage, TournamentRow,
};
use kingfisher_domain::game_tree::Outcome;

use super::{FindGamesAccess, FindGamesEvent, FindGamesView};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

struct Fixture {
    view: Entity<FindGamesView>,
    state: Rc<RefCell<FindGamesState>>,
    events: Rc<RefCell<Vec<FindGamesEvent>>>,
}

fn row(id: u64) -> GameRow {
    GameRow {
        id: GameId(id),
        white: Some(format!("White {id}")),
        white_rating: Some(2600),
        white_title: None,
        black: Some(format!("Black {id}")),
        black_rating: Some(2500),
        black_title: None,
        event: Some("Tata Steel".into()),
        site: None,
        round: None,
        date: Some("2024.01.01".into()),
        result: Outcome::WhiteWins,
        time_control: None,
        ply_count: 30,
        matched_ply: None,
    }
}

fn request() -> FindGamesRequest {
    FindGamesRequest {
        database: PathBuf::from("/tmp/games.duckdb"),
        filter: GameFilter::default(),
        condition: None,
        order: Default::default(),
        after: None,
        limit: 100,
    }
}

fn ready_state() -> FindGamesState {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = state.begin_games(request());
    let rows: Vec<GameRow> = (1..=3).map(row).collect();
    assert!(state.apply_games_update(generation, FindGamesUpdate::Hits(rows)));
    assert!(state.apply_games_update(generation, FindGamesUpdate::Count(417_457)));
    assert!(state.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult {
            total: Some(417_457),
            returned: 3,
            next: Some(GameCursor {
                sort_key: 1,
                id: GameId(1),
            }),
        }))
    ));
    let (player_gen, _) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
    assert!(state.apply_players_page(
        player_gen,
        Ok(PlayerPage {
            rows: vec![PlayerRow {
                name: "Carlsen, Magnus".into(),
                highest_rating: Some(2850),
                games: 100,
            }],
            total: 1,
            next: Some(PlayerCursor {
                sort_key: 2850,
                name: "Carlsen, Magnus".into(),
            }),
        })
    ));
    let (tournament_gen, _) = state.begin_tournaments(ListTournamentsRequest::new(PathBuf::new()));
    assert!(state.apply_tournaments_page(
        tournament_gen,
        Ok(TournamentPage {
            rows: vec![TournamentRow {
                name: "Tata Steel".into(),
                games: 500,
            }],
            total: 1,
            next: Some(TournamentCursor {
                sort_key: 500,
                name: "Tata Steel".into(),
            }),
        })
    ));
    state
}

fn open(cx: &mut TestAppContext, initial: FindGamesState) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let state = Rc::new(RefCell::new(initial));
    let reader = Rc::clone(&state);
    let access = FindGamesAccess::new(move |_| Some(reader.borrow().clone()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = FindGamesView::new(access, cx);
        let sink = Rc::clone(&sink);
        view.set_event_handler(move |event, _| sink.borrow_mut().push(event));
        view
    });
    visual.simulate_accessibility_activation();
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

#[gpui::test]
async fn keyboard_mouse_selection_and_open_work_on_games(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    assert!(visual.debug_bounds("find-count").is_some());
    assert!(visual.debug_bounds("find-game-row-1").is_some());

    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            window.focus(&view.list_focus, cx);
        });
    });
    visual.simulate_keystrokes("down");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Select(Some(1)))
    );
    let last = 2;
    assert!(fixture.state.borrow_mut().select(1).is_some());
    refresh(&fixture, visual);
    visual.simulate_keystrokes("end");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Select(Some(last)))
    );
    assert!(fixture.state.borrow_mut().select(last).is_some());
    refresh(&fixture, visual);
    visual.simulate_keystrokes("home");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Select(Some(0)))
    );
    assert!(fixture.state.borrow_mut().select(1).is_some());
    refresh(&fixture, visual);
    visual.simulate_keystrokes("enter");
    assert_eq!(
        fixture
            .events
            .borrow()
            .iter()
            .rev()
            .find(|event| matches!(event, FindGamesEvent::OpenGame(_))),
        Some(&FindGamesEvent::OpenGame(GameId(2)))
    );

    let second = visual.debug_bounds("find-game-row-1").expect("row");
    visual.simulate_click(second.center(), Modifiers::none());
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::Select(Some(1)))
    );
}

#[gpui::test]
async fn pagination_tabs_filters_chips_and_sorting_emit_queries(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    assert!(
        fixture.events.borrow().contains(&FindGamesEvent::LoadMore),
        "rendering near the end asks for the next page"
    );

    let sort = visual.debug_bounds("find-sort-Date").expect("date sort");
    visual.simulate_click(sort.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Sort(
            GameSort::Date,
            SortDirection::Descending
        ))
    );
    fixture.state.borrow_mut().begin_games(FindGamesRequest {
        order: kingfisher_app::find_games::GameOrder {
            sort: GameSort::Date,
            direction: SortDirection::Descending,
        },
        ..request()
    });
    refresh(&fixture, visual);
    let sort = visual.debug_bounds("find-sort-Date").expect("date sort");
    visual.simulate_click(sort.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Sort(
            GameSort::Date,
            SortDirection::Ascending
        ))
    );

    let players_tab = visual
        .debug_bounds("find-tab-players")
        .expect("players tab");
    visual.simulate_click(players_tab.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Tab(FindGamesTab::Players))
    );
    fixture.state.borrow_mut().set_tab(FindGamesTab::Players);
    refresh(&fixture, visual);
    let player_row = visual
        .debug_bounds("find-player-row-0")
        .expect("player row");
    visual.simulate_click(player_row.center(), Modifiers::none());
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::FilterByPlayer("Carlsen, Magnus".into()))
    );

    fixture
        .state
        .borrow_mut()
        .set_tab(FindGamesTab::Tournaments);
    refresh(&fixture, visual);
    let tour_row = visual
        .debug_bounds("find-tournament-row-0")
        .expect("tournament row");
    visual.simulate_click(tour_row.center(), Modifiers::none());
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::FilterByTournament("Tata Steel".into()))
    );

    fixture.state.borrow_mut().set_tab(FindGamesTab::Games);
    let mut state = fixture.state.borrow().clone();
    let filter = GameFilter {
        players: vec![PlayerFilter {
            name: Some("magnus".into()),
            colour: PlayerColour::White,
            rating: Some(RatingRange {
                min: 2700,
                max: 2800,
            }),
        }],
        date_from: kingfisher_app::filter_games::PartialDate::parse("2024.01.01").ok(),
        result: Some(Outcome::WhiteWins),
        event: Some("Tata Steel".into()),
        text: Some("e4".into()),
        ..GameFilter::default()
    };
    let _ = state.begin_games(FindGamesRequest {
        filter,
        ..request()
    });
    *fixture.state.borrow_mut() = state;
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-chip-player-0").is_some());
    let chip = visual.debug_bounds("find-chip-player-0").expect("chip");
    visual.simulate_click(chip.center(), Modifiers::none());
    let last = fixture.events.borrow().last().cloned();
    match last {
        Some(FindGamesEvent::Query(request)) => assert!(request.filter.players.is_empty()),
        other => panic!("expected query, got {other:?}"),
    }
    let clear = visual
        .debug_bounds("find-chips-clear")
        .expect("clear all chip");
    visual.simulate_click(clear.center(), Modifiers::none());
    match fixture.events.borrow().last().cloned() {
        Some(FindGamesEvent::Query(request)) => assert_eq!(request.filter, GameFilter::default()),
        other => panic!("expected query, got {other:?}"),
    }
}

#[gpui::test]
async fn typing_filters_and_list_search_emit_requests(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.player_input.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_keystrokes("magnus");
    let queries: Vec<_> = fixture
        .events
        .borrow()
        .iter()
        .filter_map(|event| match event {
            FindGamesEvent::Query(request) => Some(request.clone()),
            _ => None,
        })
        .collect();
    let last = queries.last().expect("query");
    assert_eq!(last.filter.players[0].name.as_deref(), Some("magnus"));
    assert_eq!(last.after, None);

    fixture.state.borrow_mut().set_tab(FindGamesTab::Players);
    refresh(&fixture, visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.players_search.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_keystrokes("carl");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::PlayerSearch("carl".into()))
    );
}

#[gpui::test]
async fn empty_filtered_view_names_the_filter_to_clear(cx: &mut TestAppContext) {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = state.begin_games(FindGamesRequest {
        filter: GameFilter {
            event: Some("Open".into()),
            ..GameFilter::default()
        },
        ..request()
    });
    state.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult::default())),
    );
    let (_fixture, visual) = open(cx, state);
    assert!(visual.debug_bounds("find-games-empty").is_some());
}

#[gpui::test]
async fn evicting_old_rows_keeps_the_scroll_anchor(cx: &mut TestAppContext) {
    let mut initial = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = initial.begin_games(request());
    let rows: Vec<GameRow> = (1..=kingfisher_app::find_games::MAX_LOADED_ROWS as u64)
        .map(row)
        .collect();
    initial.apply_games_update(generation, FindGamesUpdate::Hits(rows));
    initial.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult {
            total: Some(500_000),
            returned: kingfisher_app::find_games::MAX_LOADED_ROWS,
            next: Some(GameCursor {
                sort_key: 1,
                id: GameId(1),
            }),
        })),
    );
    let (fixture, visual) = open(cx, initial);
    fixture.view.update(visual, |view, _| {
        view.list_state.scroll_to(ListOffset {
            item_ix: 2_000,
            offset_in_item: px(4.0),
        });
    });
    draw(visual);
    fixture
        .state
        .borrow_mut()
        .apply_games_update(generation, FindGamesUpdate::Hits(vec![row(500_000)]));
    refresh(&fixture, visual);
    let top = fixture
        .view
        .read_with(visual, |view, _| view.list_state.logical_scroll_top());
    assert_eq!(top.item_ix, 1_999);
    assert_eq!(top.offset_in_item, px(4.0));
    assert_eq!(fixture.state.borrow().evicted_rows(), 1);
}
