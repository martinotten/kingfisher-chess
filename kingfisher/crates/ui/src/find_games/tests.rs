#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "each test drives several real key and mouse interactions in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, Focusable, InputEvent, Modifiers, TestAppContext, VisualTestContext, px};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter, RatingRange,
};
use kingfisher_app::find_games::{
    FindGamesProgress, FindGamesRequest, FindGamesResult, FindGamesState, FindGamesTab,
    FindGamesUpdate, GameCursor, GameId, GameRow, GameSort, ListPlayersRequest,
    ListTournamentsRequest, PlayerCursor, PlayerPage, PlayerRow, SortDirection, TournamentCursor,
    TournamentPage, TournamentRow,
};
use kingfisher_domain::game_tree::Outcome;
use shakmaty::Chess;

use super::{FilterField, FindGamesAccess, FindGamesEvent, FindGamesView};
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
        Some(&FindGamesEvent::Select(GameId(2)))
    );
    let last = 2;
    assert!(fixture.state.borrow_mut().select(1).is_some());
    refresh(&fixture, visual);
    visual.simulate_keystrokes("end");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Select(GameId(3)))
    );
    assert!(fixture.state.borrow_mut().select(last).is_some());
    refresh(&fixture, visual);
    visual.simulate_keystrokes("home");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Select(GameId(1)))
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
            .contains(&FindGamesEvent::Select(GameId(2)))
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
    fixture
        .state
        .borrow_mut()
        .set_tab(FindGamesTab::Tournaments);
    refresh(&fixture, visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.tournaments_search.update(cx, |input, cx| {
                input.focus(window, cx);
            });
        });
    });
    visual.simulate_keystrokes("tata");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::TournamentSearch("tata".into()))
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
async fn row_limit_stops_paging_and_shows_the_footer(cx: &mut TestAppContext) {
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
    let mut later = initial.clone();
    assert!(later.begin_next_games_page().is_none());
    assert!(later.is_limited());
    let (_fixture, visual) = open(cx, initial);
    let footer = visual
        .debug_bounds("find-limit-footer")
        .expect("limit footer");
    assert!(footer.size.width > px(0.0));
}

#[gpui::test]
async fn new_query_keeps_old_rows_stale_until_first_hits_replace_them(cx: &mut TestAppContext) {
    let mut initial = ready_state();
    assert!(initial.select(1).is_some());
    let (generation, _) = initial.begin_games(request());
    let (fixture, visual) = open(cx, initial);
    assert!(visual.debug_bounds("find-stale").is_some());
    assert!(visual.debug_bounds("find-game-row-1").is_some());

    assert!(
        fixture
            .state
            .borrow_mut()
            .apply_games_update(generation, FindGamesUpdate::Hits(vec![row(2), row(9)]))
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-stale").is_none());
    assert_eq!(fixture.state.borrow().selected_game(), Some(GameId(2)));
    assert_eq!(fixture.state.borrow().loaded_rows(), 2);
}

fn write_filter(fixture: &Fixture, visual: &mut VisualTestContext, field: FilterField, text: &str) {
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| {
            match field {
                FilterField::Player => view
                    .player_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::MinElo => view
                    .min_elo_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::MaxElo => view
                    .max_elo_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::DateFrom => view
                    .date_from_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::DateTo => view
                    .date_to_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::Event => view
                    .event_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::Text => view
                    .text_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
                FilterField::Condition => view
                    .condition_input
                    .update(cx, |input, cx| input.set_text(text, cx)),
            }
            view.on_input_changed(field, text.to_owned(), cx);
        });
    });
}

fn last_query(fixture: &Fixture) -> FindGamesRequest {
    fixture
        .events
        .borrow()
        .iter()
        .rev()
        .find_map(|event| match event {
            FindGamesEvent::Query(request) => Some(request.clone()),
            _ => None,
        })
        .expect("query event")
}

fn query_count(fixture: &Fixture) -> usize {
    fixture
        .events
        .borrow()
        .iter()
        .filter(|event| matches!(event, FindGamesEvent::Query(_)))
        .count()
}

fn replace_request(fixture: &Fixture, visual: &mut VisualTestContext, request: FindGamesRequest) {
    let mut state = fixture.state.borrow().clone();
    state.begin_games(request);
    *fixture.state.borrow_mut() = state;
    refresh(fixture, visual);
}

#[gpui::test]
async fn find_games_filter_inputs_cover_all_fields_and_validation(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());

    write_filter(&fixture, visual, FilterField::Player, "magnus");
    assert_eq!(
        last_query(&fixture).filter.players[0].name.as_deref(),
        Some("magnus")
    );

    let before = query_count(&fixture);
    write_filter(&fixture, visual, FilterField::MinElo, "abc");
    assert_eq!(query_count(&fixture), before);
    write_filter(&fixture, visual, FilterField::MinElo, "2700");
    let before = query_count(&fixture);
    write_filter(&fixture, visual, FilterField::MaxElo, "abc");
    assert_eq!(query_count(&fixture), before);
    write_filter(&fixture, visual, FilterField::MaxElo, "2600");
    assert_eq!(query_count(&fixture), before);
    write_filter(&fixture, visual, FilterField::MaxElo, "");
    let query = last_query(&fixture);
    let rating = query.filter.players[0].rating.expect("min rating");
    assert_eq!((rating.min, rating.max), (2700, u16::MAX));
    write_filter(&fixture, visual, FilterField::MinElo, "");
    write_filter(&fixture, visual, FilterField::MaxElo, "2800");
    let query = last_query(&fixture);
    let rating = query.filter.players[0].rating.expect("max rating");
    assert_eq!((rating.min, rating.max), (0, 2800));
    write_filter(&fixture, visual, FilterField::MaxElo, "");
    write_filter(&fixture, visual, FilterField::Player, "");
    assert!(last_query(&fixture).filter.players.is_empty());
    write_filter(&fixture, visual, FilterField::MinElo, "2500");
    let query = last_query(&fixture);
    assert_eq!(query.filter.players[0].name, None);
    assert!(query.filter.players[0].rating.is_some());
    write_filter(&fixture, visual, FilterField::MinElo, "");

    let before = query_count(&fixture);
    write_filter(&fixture, visual, FilterField::DateFrom, "bad");
    assert_eq!(query_count(&fixture), before);
    write_filter(&fixture, visual, FilterField::DateFrom, "2024");
    let before = query_count(&fixture);
    write_filter(&fixture, visual, FilterField::DateTo, "bad");
    assert_eq!(query_count(&fixture), before);
    write_filter(&fixture, visual, FilterField::DateTo, "2024.05");
    let query = last_query(&fixture);
    assert_eq!(query.filter.date_from.expect("from").year, Some(2024));
    assert_eq!(query.filter.date_to.expect("to").month, Some(5));
    write_filter(&fixture, visual, FilterField::DateFrom, "");
    write_filter(&fixture, visual, FilterField::DateTo, "");

    write_filter(&fixture, visual, FilterField::Event, "Tata Steel");
    assert_eq!(
        last_query(&fixture).filter.event.as_deref(),
        Some("Tata Steel")
    );
    write_filter(&fixture, visual, FilterField::Text, "e4");
    assert_eq!(last_query(&fixture).filter.text.as_deref(), Some("e4"));
    assert_eq!(
        last_query(&fixture).condition,
        None,
        "plain filters clear the condition"
    );

    let before = query_count(&fixture);
    write_filter(&fixture, visual, FilterField::Condition, "not a fen");
    assert_eq!(query_count(&fixture), before);
    write_filter(
        &fixture,
        visual,
        FilterField::Condition,
        "8/8/8/8/8/8/8/8 w - - 0 1",
    );
    assert_eq!(query_count(&fixture), before);
    write_filter(&fixture, visual, FilterField::Condition, "");
    assert!(last_query(&fixture).condition.is_none());
    write_filter(
        &fixture,
        visual,
        FilterField::Condition,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    );
    assert!(last_query(&fixture).condition.is_some());
    draw(visual);
}

#[gpui::test]
async fn find_games_filter_cycles_clear_chips_and_helper_formatting(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| view.cycle_colour(cx));
    });
    assert_eq!(query_count(&fixture), 0);
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| view.cycle_result(cx));
    });
    assert_eq!(last_query(&fixture).filter.result, Some(Outcome::WhiteWins));

    write_filter(&fixture, visual, FilterField::Player, "Magnus");
    for expected in [
        PlayerColour::White,
        PlayerColour::Black,
        PlayerColour::Either,
    ] {
        visual.update(|_, cx| {
            fixture.view.update(cx, |view, cx| view.cycle_colour(cx));
        });
        let query = last_query(&fixture);
        assert_eq!(query.filter.players[0].colour, expected);
        replace_request(&fixture, visual, query);
    }
    write_filter(&fixture, visual, FilterField::MinElo, "bad");
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| view.cycle_colour(cx));
    });
    write_filter(&fixture, visual, FilterField::MinElo, "");

    for expected in [
        Some(Outcome::WhiteWins),
        Some(Outcome::BlackWins),
        Some(Outcome::Draw),
        Some(Outcome::Unknown),
        None,
    ] {
        visual.update(|_, cx| {
            fixture.view.update(cx, |view, cx| view.cycle_result(cx));
        });
        let query = last_query(&fixture);
        assert_eq!(query.filter.result, expected);
        replace_request(&fixture, visual, query);
    }
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| view.clear_all(cx));
    });
    let query = last_query(&fixture);
    assert_eq!(query.filter, GameFilter::default());
    assert!(query.condition.is_none());

    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let filter = GameFilter {
        players: vec![
            PlayerFilter {
                name: Some("A".into()),
                colour: PlayerColour::White,
                rating: Some(RatingRange {
                    min: 2700,
                    max: 2800,
                }),
            },
            PlayerFilter {
                name: None,
                colour: PlayerColour::Black,
                rating: Some(RatingRange {
                    min: 2400,
                    max: 2500,
                }),
            },
            PlayerFilter {
                name: Some("C".into()),
                colour: PlayerColour::Either,
                rating: None,
            },
        ],
        date_from: Some(PartialDate::default()),
        date_to: Some(PartialDate {
            year: Some(2024),
            month: Some(2),
            day: Some(3),
        }),
        result: Some(Outcome::Unknown),
        event: Some("Tata".into()),
        text: Some("e4".into()),
        ..GameFilter::default()
    };
    state.begin_games(FindGamesRequest {
        filter,
        condition: Some(BoardCondition::Exact(Chess::new())),
        ..request()
    });
    let chips = super::describe_chips::chips(&state, Language::English);
    assert!(chips.iter().any(|chip| chip.id == "find-chip-player-0"));
    assert!(chips.iter().any(|chip| chip.id == "find-chip-colour-0"));
    assert!(chips.iter().any(|chip| chip.id == "find-chip-colour-1"));
    assert!(chips.iter().any(|chip| chip.id == "find-chip-rating-0"));
    assert!(chips.iter().any(|chip| chip.id == "find-chip-date-from"));
    assert!(chips.iter().any(|chip| chip.id == "find-chip-condition"));
    assert_eq!(
        super::describe_chips::outcome_label(Outcome::WhiteWins, Language::English),
        "1-0"
    );
    assert_eq!(
        super::describe_chips::outcome_label(Outcome::BlackWins, Language::English),
        "0-1"
    );
    assert_eq!(
        super::describe_chips::outcome_label(Outcome::Draw, Language::English),
        "½-½"
    );
    assert_eq!(super::describe_chips::player_text(&None, &None, &None), "?");
    assert_eq!(
        super::describe_chips::player_text(
            &Some("Carlsen".into()),
            &Some("GM".into()),
            &Some(2800)
        ),
        "GM Carlsen (2800)"
    );

    let (_fixture, visual) = open(cx, state);
    draw(visual);
}

#[gpui::test]
async fn find_games_chip_actions_clear_every_filter_kind(cx: &mut TestAppContext) {
    let filter = GameFilter {
        players: vec![
            PlayerFilter {
                name: Some("A".into()),
                colour: PlayerColour::White,
                rating: Some(RatingRange {
                    min: 2700,
                    max: 2800,
                }),
            },
            PlayerFilter {
                name: None,
                colour: PlayerColour::Black,
                rating: Some(RatingRange {
                    min: 2400,
                    max: 2500,
                }),
            },
        ],
        date_from: Some(PartialDate {
            year: Some(2024),
            month: Some(1),
            day: Some(2),
        }),
        date_to: Some(PartialDate {
            year: Some(2024),
            month: Some(12),
            day: Some(31),
        }),
        result: Some(Outcome::WhiteWins),
        event: Some("Tata".into()),
        text: Some("e4".into()),
        ..GameFilter::default()
    };
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    state.begin_games(FindGamesRequest {
        filter,
        condition: Some(BoardCondition::Exact(Chess::new())),
        ..request()
    });
    let (fixture, visual) = open(cx, state);
    let actions = [
        super::describe_chips::ChipAction::Player(9),
        super::describe_chips::ChipAction::Player(0),
        super::describe_chips::ChipAction::Colour(9),
        super::describe_chips::ChipAction::Colour(0),
        super::describe_chips::ChipAction::Rating(0),
        super::describe_chips::ChipAction::Rating(1),
        super::describe_chips::ChipAction::DateFrom,
        super::describe_chips::ChipAction::DateTo,
        super::describe_chips::ChipAction::Result,
        super::describe_chips::ChipAction::Event,
        super::describe_chips::ChipAction::Text,
        super::describe_chips::ChipAction::Condition,
    ];
    for action in actions {
        visual.update(|_, cx| {
            fixture
                .view
                .update(cx, |view, cx| view.clear_chip(action, cx));
        });
        assert!(matches!(
            fixture.events.borrow().last(),
            Some(FindGamesEvent::Query(_))
        ));
    }
    let last = last_query(&fixture);
    assert!(last.condition.is_none());
    visual.update(|_, cx| {
        let text = fixture
            .view
            .read_with(cx, |view, cx| view.condition_input.read(cx).text());
        assert_eq!(text, "");
    });
}

#[gpui::test]
async fn find_games_progress_error_and_missing_state_render(cx: &mut TestAppContext) {
    let mut state = ready_state();
    let (generation, _) = state.begin_games(request());
    let (fixture, visual) = open(cx, state);
    let cancel = visual.debug_bounds("find-cancel").expect("cancel");
    visual.simulate_click(cancel.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Cancel)
    );
    assert!(fixture.state.borrow_mut().apply_games_update(
        generation,
        FindGamesUpdate::Progress(FindGamesProgress {
            scanned: 10,
            matched: 2,
        })
    ));
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-cancel").is_some());
    assert!(fixture.state.borrow_mut().apply_games_update(
        generation,
        FindGamesUpdate::Finished(Err(
            kingfisher_app::find_games::FindGamesError::DatabaseNotFound(PathBuf::from("missing"))
        ))
    ));
    refresh(&fixture, visual);
    let dismiss = visual
        .debug_bounds("find-error-dismiss")
        .expect("dismiss error");
    visual.simulate_click(dismiss.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::DismissError)
    );

    let (view, visual) =
        cx.add_window_view(|_, cx| FindGamesView::new(FindGamesAccess::new(|_| None), cx));
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.refresh(cx);
            assert!(view.state().is_none());
            view.focus_list(window, cx);
            view.focus_players(window, cx);
            view.focus_tournaments(window, cx);
            assert_eq!(view.focus_handle(cx), view.list_focus);
            view.emit_inputs(cx);
            view.cycle_colour(cx);
            view.cycle_result(cx);
            view.clear_all(cx);
            view.clear_chip(super::describe_chips::ChipAction::Player(0), cx);
            view.move_game_selection(1, cx);
            view.set_game_selection(0, cx);
            view.select_game(0, cx);
            view.emit(FindGamesEvent::Cancel, cx);
        });
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
}

fn key_event(key: &str) -> gpui::KeyDownEvent {
    gpui::KeyDownEvent {
        keystroke: gpui::Keystroke {
            modifiers: Modifiers::none(),
            key: key.to_owned(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

fn press_game_key(fixture: &Fixture, visual: &mut VisualTestContext, key: &str) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.game_key(&event, window, cx));
    });
}

fn press_player_key(fixture: &Fixture, visual: &mut VisualTestContext, key: &str) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.player_key(&event, window, cx));
    });
}

fn press_tournament_key(fixture: &Fixture, visual: &mut VisualTestContext, key: &str) {
    let event = key_event(key);
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.tournament_key(&event, window, cx));
    });
}

#[gpui::test]
async fn find_games_key_navigation_covers_games_players_and_tournaments(cx: &mut TestAppContext) {
    let mut initial = ready_state();
    assert!(initial.select(1).is_some());
    let (fixture, visual) = open(cx, initial);
    for key in [
        "down",
        "up",
        "page_down",
        "page_up",
        "pagedown",
        "pageup",
        "home",
        "end",
        "other",
        "enter",
    ] {
        press_game_key(&fixture, visual, key);
    }
    assert!(
        fixture
            .events
            .borrow()
            .iter()
            .any(|event| matches!(event, FindGamesEvent::OpenGame(GameId(2))))
    );

    press_player_key(&fixture, visual, "down");
    press_player_key(&fixture, visual, "home");
    press_player_key(&fixture, visual, "end");
    press_player_key(&fixture, visual, "up");
    press_player_key(&fixture, visual, "other");
    press_player_key(&fixture, visual, "enter");
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::SelectPlayer(0))
    );
    press_tournament_key(&fixture, visual, "down");
    press_tournament_key(&fixture, visual, "home");
    press_tournament_key(&fixture, visual, "end");
    press_tournament_key(&fixture, visual, "up");
    press_tournament_key(&fixture, visual, "other");
    press_tournament_key(&fixture, visual, "enter");
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::FilterByTournament("Tata Steel".into()))
    );

    fixture.state.borrow_mut().select_player(0);
    fixture.state.borrow_mut().select_tournament(0);
    refresh(&fixture, visual);
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, _| {
            view.selected_player = None;
            view.selected_tournament = None;
        });
    });
    press_player_key(&fixture, visual, "down");
    press_tournament_key(&fixture, visual, "down");
    visual.update(|_, cx| {
        fixture.view.update(cx, |view, _| {
            view.selected_player = Some(9);
            view.selected_tournament = Some(9);
        });
    });
    press_player_key(&fixture, visual, "enter");
    press_tournament_key(&fixture, visual, "enter");

    let mut empty = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = empty.begin_games(request());
    assert!(empty.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult::default()))
    ));
    let (empty_fixture, visual) = open(cx, empty);
    for key in ["down", "up", "home", "end", "enter"] {
        press_game_key(&empty_fixture, visual, key);
        press_player_key(&empty_fixture, visual, key);
        press_tournament_key(&empty_fixture, visual, key);
    }
    visual.update(|_, cx| {
        empty_fixture
            .view
            .update(cx, |view, cx| view.select_game(0, cx));
    });

    let (view, visual) =
        cx.add_window_view(|_, cx| FindGamesView::new(FindGamesAccess::new(|_| None), cx));
    let event = key_event("down");
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.game_key(&event, window, cx);
            view.player_key(&event, window, cx);
            view.tournament_key(&event, window, cx);
        });
    });
}

#[gpui::test]
async fn find_games_sorting_empty_state_and_double_click_open(cx: &mut TestAppContext) {
    let mut empty = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = empty.begin_games(request());
    empty.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult::default())),
    );
    let (_fixture, visual) = open(cx, empty);
    assert!(visual.debug_bounds("find-games-empty").is_some());

    let mut ascending = ready_state();
    let order = kingfisher_app::find_games::GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Ascending,
    };
    let (generation, _) = ascending.begin_games(FindGamesRequest { order, ..request() });
    let rows: Vec<GameRow> = (1..=3).map(row).collect();
    ascending.apply_games_update(generation, FindGamesUpdate::Hits(rows));
    ascending.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult {
            total: Some(3),
            returned: 3,
            next: None,
        })),
    );
    let (fixture, visual) = open(cx, ascending);
    let sort = visual.debug_bounds("find-sort-Date").expect("date sort");
    visual.simulate_click(sort.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Sort(
            GameSort::Date,
            SortDirection::Descending
        ))
    );
    let row = visual.debug_bounds("find-game-row-0").expect("row");
    visual.update(|window, cx| {
        window.dispatch_event(
            gpui::MouseDownEvent {
                position: row.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            gpui::MouseUpEvent {
                position: row.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
            }
            .to_platform_input(),
            cx,
        );
    });
    visual.run_until_parked();
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::OpenGame(GameId(1)))
    );
}

#[gpui::test]
async fn find_games_lists_render_selected_rows_sorting_loading_and_search(cx: &mut TestAppContext) {
    let mut state = ready_state();
    let (player_gen, _) = state.begin_players(ListPlayersRequest {
        sort: kingfisher_app::find_games::PlayerSort::Name,
        direction: SortDirection::Ascending,
        ..ListPlayersRequest::new(PathBuf::new())
    });
    assert!(state.apply_players_page(
        player_gen,
        Ok(PlayerPage {
            rows: vec![
                PlayerRow {
                    name: "Alice".into(),
                    highest_rating: None,
                    games: 5,
                },
                PlayerRow {
                    name: "Bob".into(),
                    highest_rating: Some(2600),
                    games: 4,
                },
            ],
            total: 10,
            next: Some(PlayerCursor {
                sort_key: 2,
                name: "Bob".into(),
            }),
        })
    ));
    assert!(state.select_player(0).is_some());
    let (tour_gen, _) = state.begin_tournaments(ListTournamentsRequest {
        sort: kingfisher_app::find_games::TournamentSort::Name,
        direction: SortDirection::Ascending,
        ..ListTournamentsRequest::new(PathBuf::new())
    });
    assert!(state.apply_tournaments_page(
        tour_gen,
        Ok(TournamentPage {
            rows: vec![
                TournamentRow {
                    name: "Alpha".into(),
                    games: 5,
                },
                TournamentRow {
                    name: "Beta".into(),
                    games: 4,
                },
            ],
            total: 10,
            next: Some(TournamentCursor {
                sort_key: 2,
                name: "Beta".into(),
            }),
        })
    ));
    assert!(state.select_tournament(0).is_some());
    let (fixture, visual) = open(cx, state);
    fixture.state.borrow_mut().set_tab(FindGamesTab::Players);
    refresh(&fixture, visual);
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::LoadMorePlayers)
    );
    assert!(visual.debug_bounds("find-player-row-0").is_some());
    for id in [
        "find-sort-player-Name",
        "find-sort-player-Rating",
        "find-sort-player-Games",
    ] {
        let button = visual.debug_bounds(id).expect("player sort");
        visual.simulate_click(button.center(), Modifiers::none());
        assert!(matches!(
            fixture.events.borrow().last(),
            Some(FindGamesEvent::SortPlayers(_, _))
        ));
    }

    fixture
        .state
        .borrow_mut()
        .set_tab(FindGamesTab::Tournaments);
    refresh(&fixture, visual);
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::LoadMoreTournaments)
    );
    assert!(visual.debug_bounds("find-tournament-row-0").is_some());
    for id in ["find-sort-tournament-Name", "find-sort-tournament-Games"] {
        let button = visual.debug_bounds(id).expect("tournament sort");
        visual.simulate_click(button.center(), Modifiers::none());
        assert!(matches!(
            fixture.events.borrow().last(),
            Some(FindGamesEvent::SortTournaments(_, _))
        ));
    }
}
