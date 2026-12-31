#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "each test drives several real key and mouse interactions in sequence"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Entity, Focusable, InputEvent, Modifiers, TestAppContext, VisualTestContext, px};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter, RatingRange,
};
use kingfisher_app::find_games::{
    FindGamesProgress, FindGamesRequest, FindGamesResult, FindGamesState, FindGamesTab,
    FindGamesUpdate, GameCursor, GameId, GameRow, GameSort, ListPlayersRequest,
    ListTournamentsRequest, PlayerCursor, PlayerPage, PlayerRow, PositionMatch, SortDirection,
    TournamentCursor, TournamentPage, TournamentRow,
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
    let access = FindGamesAccess::new(move |_| Some(Arc::new(reader.borrow().clone())));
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

fn a11y_tree(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree")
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
    visual.simulate_keystrokes("enter");
    let events = fixture.events.borrow().clone();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, FindGamesEvent::OpenGame(_)))
    );
    visual.simulate_keystrokes("down");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::Select(GameId(1)))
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
    assert!(fixture.events.borrow().contains(&FindGamesEvent::Sort(
        GameSort::Date,
        SortDirection::Descending
    )));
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
    assert!(fixture.events.borrow().contains(&FindGamesEvent::Sort(
        GameSort::Date,
        SortDirection::Ascending
    )));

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
            FindGamesEvent::Query(request) | FindGamesEvent::FilterEdited(request) => {
                Some(request.clone())
            }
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
            FindGamesEvent::Query(request) | FindGamesEvent::FilterEdited(request) => {
                Some(request.clone())
            }
            _ => None,
        })
        .expect("query event")
}

fn query_count(fixture: &Fixture) -> usize {
    fixture
        .events
        .borrow()
        .iter()
        .filter(|event| {
            matches!(
                event,
                FindGamesEvent::Query(_) | FindGamesEvent::FilterEdited(_)
            )
        })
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
        fixture
            .view
            .update(cx, |view, cx| view.choose_result(1, cx));
    });
    assert_eq!(last_query(&fixture).filter.result, Some(Outcome::WhiteWins));

    let chosen = last_query(&fixture);
    replace_request(&fixture, visual, chosen);
    write_filter(&fixture, visual, FilterField::Player, "Magnus");
    // A further condition keeps the chosen result.
    assert_eq!(last_query(&fixture).filter.result, Some(Outcome::WhiteWins));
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

    for (index, expected) in [
        (1, Some(Outcome::WhiteWins)),
        (2, Some(Outcome::BlackWins)),
        (3, Some(Outcome::Draw)),
        (4, Some(Outcome::Unknown)),
        (0, None),
    ] {
        visual.update(|_, cx| {
            fixture
                .view
                .update(cx, |view, cx| view.choose_result(index, cx));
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
            view.submit_inputs(cx);
            view.cycle_colour(cx);
            view.choose_result(1, cx);
            view.clear_all(cx);
            view.clear_chip(super::describe_chips::ChipAction::Player(0), cx);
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
            .contains(&FindGamesEvent::SelectPlayer("Carlsen, Magnus".into()))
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

    fixture.state.borrow_mut().select_player("Carlsen, Magnus");
    fixture.state.borrow_mut().select_tournament("Tata Steel");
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
            view.selected_player = Some("missing".into());
            view.selected_tournament = Some("missing".into());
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
    assert!(state.select_player("Alice").is_some());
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
    assert!(state.select_tournament("Alpha").is_some());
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
        assert!(
            fixture
                .events
                .borrow()
                .iter()
                .any(|event| { matches!(event, FindGamesEvent::SortPlayers(_, _)) })
        );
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
        assert!(
            fixture
                .events
                .borrow()
                .iter()
                .any(|event| { matches!(event, FindGamesEvent::SortTournaments(_, _)) })
        );
    }
}

fn open_wired(
    cx: &mut TestAppContext,
    initial: FindGamesState,
) -> (Fixture, &mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let state = Rc::new(RefCell::new(initial));
    let reader = Rc::clone(&state);
    let access = FindGamesAccess::new(move |_| Some(Arc::new(reader.borrow().clone())));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    let state_for_handler = Rc::clone(&state);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let mut view = FindGamesView::new(access, cx);
        let sink = Rc::clone(&sink);
        view.set_event_handler(move |event, _| {
            sink.borrow_mut().push(event.clone());
            match event {
                FindGamesEvent::FilterEdited(request) => {
                    state_for_handler
                        .borrow_mut()
                        .schedule_filter(request, std::time::Instant::now());
                }
                FindGamesEvent::Query(request) => {
                    state_for_handler.borrow_mut().submit_filter(request);
                }
                FindGamesEvent::FilterByPlayer(name) => {
                    let mut state = state_for_handler.borrow_mut();
                    let mut request = state.request().clone();
                    request.filter.players = vec![PlayerFilter {
                        name: Some(name),
                        ..PlayerFilter::default()
                    }];
                    state.submit_filter(request);
                }
                _ => {}
            }
        });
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

fn type_into(fixture: &Fixture, visual: &mut VisualTestContext, field: FilterField, text: &str) {
    focus_input(&fixture.view, visual, field);
    for character in text.chars() {
        visual.simulate_input(&character.to_string());
        visual.run_until_parked();
        fixture.view.update(visual, |view, cx| {
            view.refresh(cx);
        });
        visual.run_until_parked();
    }
}

fn focus_input(view: &Entity<FindGamesView>, visual: &mut VisualTestContext, field: FilterField) {
    visual.update(|window, cx| {
        view.update(cx, |view, cx| match field {
            FilterField::Player => view
                .player_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::MinElo => view
                .min_elo_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::MaxElo => view
                .max_elo_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::DateFrom => view
                .date_from_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::DateTo => view
                .date_to_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::Event => view
                .event_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::Text => view
                .text_input
                .update(cx, |input, cx| input.focus(window, cx)),
            FilterField::Condition => view
                .condition_input
                .update(cx, |input, cx| input.focus(window, cx)),
        });
    });
}

fn input_text(
    view: &Entity<FindGamesView>,
    visual: &VisualTestContext,
    field: FilterField,
) -> String {
    view.read_with(visual, |view, cx| match field {
        FilterField::Player => view.player_input.read(cx).text(),
        FilterField::MinElo => view.min_elo_input.read(cx).text(),
        FilterField::MaxElo => view.max_elo_input.read(cx).text(),
        FilterField::DateFrom => view.date_from_input.read(cx).text(),
        FilterField::DateTo => view.date_to_input.read(cx).text(),
        FilterField::Event => view.event_input.read(cx).text(),
        FilterField::Text => view.text_input.read(cx).text(),
        FilterField::Condition => view.condition_input.read(cx).text(),
    })
}

#[gpui::test]
async fn find_games_typing_keeps_draft_text_with_wired_state(cx: &mut TestAppContext) {
    let (fixture, visual) = open_wired(cx, ready_state());
    type_into(&fixture, visual, FilterField::Player, "Magnus ");
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::Player),
        "Magnus "
    );
    type_into(&fixture, visual, FilterField::Player, "Carlsen");
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::Player),
        "Magnus Carlsen"
    );
    assert_eq!(
        fixture.state.borrow().filter().players[0].name.as_deref(),
        Some("Magnus Carlsen")
    );

    type_into(&fixture, visual, FilterField::DateFrom, "2020");
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::DateFrom),
        "2020"
    );
    type_into(&fixture, visual, FilterField::DateFrom, ".05");
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::DateFrom),
        "2020.05"
    );
    assert_eq!(
        fixture
            .state
            .borrow()
            .filter()
            .date_from
            .expect("date")
            .year,
        Some(2020)
    );

    type_into(&fixture, visual, FilterField::MinElo, "2500");
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::MinElo),
        "2500"
    );
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::MaxElo),
        "",
        "min rating must not fill the maximum field"
    );
    let filter = fixture.state.borrow().filter().clone();
    assert_eq!(
        filter.players[0].rating,
        Some(RatingRange {
            min: 2500,
            max: u16::MAX
        })
    );
    assert!(!fixture.state.borrow().loading());
    assert_eq!(fixture.state.borrow().generation(), 1);
    assert!(
        fixture
            .events
            .borrow()
            .iter()
            .all(|event| !matches!(event, FindGamesEvent::Query(_)))
    );
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert!(
        fixture
            .events
            .borrow()
            .iter()
            .any(|event| matches!(event, FindGamesEvent::Query(_)))
    );
    assert!(fixture.state.borrow().next_filter_deadline().is_none());
}

#[gpui::test]
async fn find_games_result_and_position_choices_and_board_event(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    let select = visual
        .debug_bounds("find-result-select")
        .expect("result select");
    visual.simulate_click(select.center(), Modifiers::none());
    let option = visual
        .debug_bounds("find-result-select-option-1")
        .expect("white option");
    visual.simulate_click(option.center(), Modifiers::none());
    assert!(fixture.events.borrow().iter().any(|event| matches!(
        event,
        FindGamesEvent::Query(request) if request.filter.result == Some(Outcome::WhiteWins)
    )));

    let more = visual
        .debug_bounds("find-more-filters")
        .expect("more filters button");
    visual.simulate_click(more.center(), Modifiers::none());
    draw(visual);
    assert!(visual.debug_bounds("find-field-event").is_some());
    assert!(visual.debug_bounds("find-field-condition").is_some());
    write_filter(
        &fixture,
        visual,
        FilterField::Condition,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    );
    let position_select = visual
        .debug_bounds("find-position-select")
        .expect("position select");
    visual.simulate_click(position_select.center(), Modifiers::none());
    let contained = visual
        .debug_bounds("find-position-select-option-1")
        .expect("contained option");
    visual.simulate_click(contained.center(), Modifiers::none());
    assert!(fixture.events.borrow().iter().any(|event| matches!(
        event,
        FindGamesEvent::Query(request) if matches!(request.condition, Some(BoardCondition::Pieces(_)))
    )));
    let board = visual
        .debug_bounds("find-use-board-position")
        .expect("board position button");
    visual.simulate_click(board.center(), Modifiers::none());
    let select = visual
        .debug_bounds("find-position-select")
        .expect("position select again");
    visual.simulate_click(select.center(), Modifiers::none());
    let exact = visual
        .debug_bounds("find-position-select-option-0")
        .expect("exact option");
    visual.simulate_click(exact.center(), Modifiers::none());
    assert!(fixture.events.borrow().iter().any(|event| matches!(
        event,
        FindGamesEvent::Query(request) if matches!(request.condition, Some(BoardCondition::Exact(_)))
    )));
    let board = visual
        .debug_bounds("find-use-board-position")
        .expect("board position button");
    visual.simulate_click(board.center(), Modifiers::none());
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::UseBoardPosition(PositionMatch::Exact))
    );
}

#[gpui::test]
async fn find_games_new_search_same_row_count_loads_more_and_failed_page_retries(
    cx: &mut TestAppContext,
) {
    let mut state = ready_state();
    let (fixture, visual) = open(cx, state.clone());
    assert!(
        fixture
            .events
            .borrow()
            .iter()
            .any(|event| matches!(event, FindGamesEvent::LoadMore))
    );

    let (generation, _) = state.begin_games(FindGamesRequest {
        filter: GameFilter {
            event: Some("New".into()),
            ..GameFilter::default()
        },
        ..request()
    });
    let rows: Vec<GameRow> = (10..13).map(row).collect();
    state.apply_games_update(generation, FindGamesUpdate::Hits(rows));
    state.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult {
            total: Some(500_000),
            returned: 3,
            next: Some(GameCursor {
                sort_key: 10,
                id: GameId(10),
            }),
        })),
    );
    *fixture.state.borrow_mut() = state;
    let before = fixture
        .events
        .borrow()
        .iter()
        .filter(|event| matches!(event, FindGamesEvent::LoadMore))
        .count();
    refresh(&fixture, visual);
    let after = fixture
        .events
        .borrow()
        .iter()
        .filter(|event| matches!(event, FindGamesEvent::LoadMore))
        .count();
    assert!(
        after > before,
        "same row count in a new search must still page"
    );

    let mut state = fixture.state.borrow().clone();
    let (page_generation, _) = state.begin_next_games_page().expect("page two");
    state.apply_games_update(
        page_generation,
        FindGamesUpdate::Finished(Err(
            kingfisher_app::find_games::FindGamesError::DatabaseNotFound(PathBuf::from("gone")),
        )),
    );
    *fixture.state.borrow_mut() = state;
    refresh(&fixture, visual);
    let retry = visual.debug_bounds("find-retry").expect("retry button");
    visual.simulate_click(retry.center(), Modifiers::none());
    assert!(fixture.events.borrow().contains(&FindGamesEvent::Retry));
}

#[gpui::test]
async fn find_games_external_filter_changes_replace_draft_fields(cx: &mut TestAppContext) {
    let mut state = ready_state();
    let filter = GameFilter {
        players: vec![PlayerFilter {
            name: Some("Magnus".into()),
            colour: PlayerColour::White,
            rating: Some(RatingRange {
                min: 2700,
                max: 2800,
            }),
        }],
        date_from: PartialDate::parse("2024.01.01").ok(),
        event: Some("Tata".into()),
        ..GameFilter::default()
    };
    state.begin_games(FindGamesRequest {
        filter,
        ..request()
    });
    let (fixture, visual) = open_wired(cx, state);
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::Player),
        "Magnus"
    );
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::MaxElo),
        "2800"
    );
    assert_eq!(
        input_text(&fixture.view, visual, FilterField::DateFrom),
        "2024.01.01"
    );
    let clear = visual.debug_bounds("find-chips-clear").expect("clear");
    visual.simulate_click(clear.center(), Modifiers::none());
    visual.run_until_parked();
    fixture.view.update(visual, |view, cx| view.refresh(cx));
    visual.run_until_parked();
    for field in [
        FilterField::Player,
        FilterField::MinElo,
        FilterField::MaxElo,
        FilterField::DateFrom,
        FilterField::Event,
    ] {
        assert_eq!(input_text(&fixture.view, visual, field), "");
    }
}

#[gpui::test]
async fn find_games_drawing_fifty_thousand_rows_costs_like_hundred_rows(cx: &mut TestAppContext) {
    fn large_state(count: usize) -> FindGamesState {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
        let (generation, _) = state.begin_games(request());
        let rows: Vec<GameRow> = (0..count as u64).map(row).collect();
        state.apply_games_update(generation, FindGamesUpdate::Hits(rows));
        state.apply_games_update(
            generation,
            FindGamesUpdate::Finished(Ok(FindGamesResult {
                total: Some(count as u64),
                returned: count,
                next: None,
            })),
        );
        state
    }
    let (small, visual) = open(cx, large_state(100));
    let started = std::time::Instant::now();
    for _ in 0..5 {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        visual.run_until_parked();
    }
    let small_time = started.elapsed();
    let _ = small;

    let (large, visual) = open(cx, large_state(50_000));
    let started = std::time::Instant::now();
    for _ in 0..5 {
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        visual.run_until_parked();
    }
    let large_time = started.elapsed();
    let _ = large;
    assert!(
        large_time < small_time * 3 + std::time::Duration::from_millis(150),
        "small {small_time:?}, large {large_time:?}"
    );
}

#[gpui::test]
async fn filter_bar_is_only_shown_on_the_games_tab(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    assert!(visual.debug_bounds("find-filter-bar").is_some());
    fixture.state.borrow_mut().set_tab(FindGamesTab::Players);
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-filter-bar").is_none());
    fixture
        .state
        .borrow_mut()
        .set_tab(FindGamesTab::Tournaments);
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-filter-bar").is_none());
    fixture.state.borrow_mut().set_tab(FindGamesTab::Games);
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-filter-bar").is_some());
}

#[gpui::test]
async fn progress_lives_in_the_header_and_errors_push_the_table(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, ready_state());
    assert!(visual.debug_bounds("find-status-slot").is_none());
    let idle_y = visual
        .debug_bounds("find-game-row-0")
        .expect("row")
        .origin
        .y;
    let (generation, _) = fixture.state.borrow_mut().begin_games(request());
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-progress").is_some());
    assert!(visual.debug_bounds("find-progress-bar").is_some());
    assert!(visual.debug_bounds("find-count").is_none());
    let header = visual.debug_bounds("find-header").expect("header");
    let progress = visual.debug_bounds("find-progress").expect("progress");
    assert!(progress.center().y < header.bottom());
    let loading_y = visual
        .debug_bounds("find-game-row-0")
        .expect("stale row")
        .origin
        .y;
    assert!(loading_y >= idle_y);
    fixture.state.borrow_mut().apply_games_update(
        generation,
        FindGamesUpdate::Finished(Err(kingfisher_app::find_games::FindGamesError::Cancelled)),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-error-row").is_some());
    let error_y = visual
        .debug_bounds("find-game-row-0")
        .expect("row after failure")
        .origin
        .y;
    assert!(error_y > idle_y, "an error notice pushes content down");
}

#[gpui::test]
async fn tables_align_their_headers_with_cells_in_text_and_numeric_columns(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, ready_state());
    for (head, cell) in [
        ("find-head-id", "find-cell-1-id"),
        ("find-head-white", "find-cell-1-white"),
        ("find-head-black", "find-cell-1-black"),
        ("find-head-event", "find-cell-1-event"),
        ("find-head-result", "find-cell-1-result"),
        ("find-head-date", "find-cell-1-date"),
        ("find-head-plies", "find-cell-1-plies"),
    ] {
        let head = visual.debug_bounds(head).expect("header cell");
        let cell = visual.debug_bounds(cell).expect("body cell");
        assert_eq!(head.origin.x, cell.origin.x, "{head:?} vs {cell:?}");
        assert_eq!(head.size.width, cell.size.width, "{head:?} vs {cell:?}");
    }
    fixture.state.borrow_mut().set_tab(FindGamesTab::Players);
    refresh(&fixture, visual);
    for (head, cell) in [
        ("find-sort-player-Name", "find-player-cell-0-name"),
        ("find-sort-player-Rating", "find-player-cell-0-rating"),
        ("find-sort-player-Games", "find-player-cell-0-games"),
    ] {
        let head = visual.debug_bounds(head).expect("player head");
        let cell = visual.debug_bounds(cell).expect("player cell");
        assert_eq!(head.origin.x, cell.origin.x, "{head:?} vs {cell:?}");
        assert_eq!(head.size.width, cell.size.width, "{head:?} vs {cell:?}");
    }
    fixture
        .state
        .borrow_mut()
        .set_tab(FindGamesTab::Tournaments);
    refresh(&fixture, visual);
    for (head, cell) in [
        ("find-sort-tournament-Name", "find-tournament-cell-0-name"),
        ("find-sort-tournament-Games", "find-tournament-cell-0-games"),
    ] {
        let head = visual.debug_bounds(head).expect("tournament head");
        let cell = visual.debug_bounds(cell).expect("tournament cell");
        assert_eq!(head.origin.x, cell.origin.x, "{head:?} vs {cell:?}");
        assert_eq!(head.size.width, cell.size.width, "{head:?} vs {cell:?}");
    }
}

#[gpui::test]
async fn common_filters_are_visible_and_the_rest_live_behind_an_active_count(
    cx: &mut TestAppContext,
) {
    let mut state = ready_state();
    state.begin_games(FindGamesRequest {
        filter: GameFilter {
            event: Some("Tata Steel".into()),
            text: Some("e4".into()),
            ..GameFilter::default()
        },
        ..request()
    });
    let (_fixture, visual) = open(cx, state);
    for id in [
        "find-field-player",
        "find-field-min-elo",
        "find-field-max-elo",
        "find-field-date-from",
        "find-field-date-to",
        "find-result-select",
        "find-more-filters",
    ] {
        assert!(visual.debug_bounds(id).is_some(), "{id} is visible");
    }
    for id in [
        "find-field-event",
        "find-field-text",
        "find-field-condition",
        "find-filter-colour",
        "find-position-select",
        "find-use-board-position",
    ] {
        assert!(visual.debug_bounds(id).is_none(), "{id} is hidden");
    }
    let tree = a11y_tree(visual);
    assert!(tree.contains("More filters (2)"), "{tree}");
    assert!(tree.contains('×'), "every chip shows a clear mark: {tree}");
    let more = visual.debug_bounds("find-more-filters").expect("more");
    visual.simulate_click(more.center(), Modifiers::none());
    draw(visual);
    for id in [
        "find-field-event",
        "find-field-text",
        "find-field-condition",
        "find-filter-colour",
        "find-position-select",
        "find-use-board-position",
    ] {
        assert!(visual.debug_bounds(id).is_some(), "{id} is revealed");
    }
}

#[gpui::test]
async fn ids_and_elo_render_without_thousands_separators(cx: &mut TestAppContext) {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = state.begin_games(request());
    let mut big = row(697_529);
    big.white_rating = Some(1853);
    state.apply_games_update(generation, FindGamesUpdate::Hits(vec![big]));
    state.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Ok(FindGamesResult {
            total: Some(1),
            returned: 1,
            next: None,
        })),
    );
    let (fixture, visual) = open(cx, state);
    let tree = a11y_tree(visual);
    assert!(tree.contains("White 697529 (1853)"), "{tree}");
    assert!(!tree.contains("697,529"), "{tree}");
    assert!(!tree.contains("1,853"), "{tree}");
    assert!(visual.debug_bounds("find-count").is_some());
    let _ = fixture;
}

fn player_list_with_failed_second_page() -> FindGamesState {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
    state.apply_players_page(
        generation,
        Ok(PlayerPage {
            rows: vec![
                PlayerRow {
                    name: "Alice".into(),
                    highest_rating: Some(2500),
                    games: 2,
                },
                PlayerRow {
                    name: "Bob".into(),
                    highest_rating: Some(2400),
                    games: 1,
                },
            ],
            total: 10,
            next: Some(PlayerCursor {
                sort_key: 2400,
                name: "Bob".into(),
            }),
        }),
    );
    let (_, _) = state.begin_next_players_page().expect("next page");
    state.apply_players_page(
        generation,
        Err(kingfisher_app::find_games::FindGamesError::Cancelled),
    );
    state.set_tab(FindGamesTab::Players);
    state
}

#[gpui::test]
async fn list_errors_show_retry_and_stop_automatic_page_loading(cx: &mut TestAppContext) {
    let state = player_list_with_failed_second_page();
    assert!(!state.has_more_players());
    let (fixture, visual) = open(cx, state);
    assert!(
        !fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::LoadMorePlayers)
    );
    assert!(visual.debug_bounds("find-players-error").is_some());
    assert!(visual.debug_bounds("find-player-row-0").is_some());
    let dismiss = visual
        .debug_bounds("find-players-error-dismiss")
        .expect("players error dismiss");
    visual.simulate_click(dismiss.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::DismissError)
    );
    let retry = visual
        .debug_bounds("find-players-retry")
        .expect("players retry");
    visual.simulate_click(retry.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::RetryPlayers)
    );
}

#[gpui::test]
async fn tournament_errors_show_retry_and_stop_automatic_page_loading(cx: &mut TestAppContext) {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = state.begin_tournaments(ListTournamentsRequest::new(PathBuf::new()));
    state.apply_tournaments_page(
        generation,
        Ok(TournamentPage {
            rows: vec![TournamentRow {
                name: "Tata Steel".into(),
                games: 10,
            }],
            total: 5,
            next: Some(TournamentCursor {
                sort_key: 10,
                name: "Tata Steel".into(),
            }),
        }),
    );
    let _ = state.begin_next_tournaments_page().expect("next page");
    state.apply_tournaments_page(
        generation,
        Err(kingfisher_app::find_games::FindGamesError::Cancelled),
    );
    state.set_tab(FindGamesTab::Tournaments);
    assert!(!state.has_more_tournaments());
    let (fixture, visual) = open(cx, state);
    assert!(
        !fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::LoadMoreTournaments)
    );
    assert!(visual.debug_bounds("find-tournaments-error").is_some());
    let retry = visual
        .debug_bounds("find-tournaments-retry")
        .expect("tournaments retry");
    visual.simulate_click(retry.center(), Modifiers::none());
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&FindGamesEvent::RetryTournaments)
    );
}

#[gpui::test]
async fn failed_second_game_page_keeps_rows_fresh(cx: &mut TestAppContext) {
    let mut state = ready_state();
    let (generation, _) = state.begin_next_games_page().expect("next page");
    assert!(state.apply_games_update(
        generation,
        FindGamesUpdate::Finished(Err(kingfisher_app::find_games::FindGamesError::Cancelled))
    ));
    assert!(state.error().is_some());
    assert!(!state.is_stale());
    let (fixture, visual) = open(cx, state);
    assert!(visual.debug_bounds("find-stale").is_none());
    assert!(visual.debug_bounds("find-game-row-0").is_some());
    let _ = fixture;
}

#[gpui::test]
async fn list_selection_is_kept_by_name_when_rows_change(cx: &mut TestAppContext) {
    let mut state = ready_state();
    state.set_tab(FindGamesTab::Players);
    assert!(state.select_player("Carlsen, Magnus").is_some());
    let (fixture, visual) = open(cx, state);
    let row = visual
        .debug_bounds("find-player-row-0")
        .expect("player row");
    visual.simulate_click(row.center(), Modifiers::none());
    assert!(
        fixture
            .events
            .borrow()
            .contains(&FindGamesEvent::SelectPlayer("Carlsen, Magnus".into()))
    );
    let mut updated = fixture.state.borrow().clone();
    let (generation, _) = updated.begin_players(ListPlayersRequest::new(PathBuf::new()));
    updated.apply_players_page(
        generation,
        Ok(PlayerPage {
            rows: vec![PlayerRow {
                name: "Carlsen, Magnus".into(),
                highest_rating: Some(2850),
                games: 100,
            }],
            total: 1,
            next: None,
        }),
    );
    assert_eq!(
        updated.selected_player().map(|row| row.name.as_str()),
        Some("Carlsen, Magnus")
    );
}

#[gpui::test]
async fn list_search_keeps_old_rows_visible_until_the_new_page_arrives(cx: &mut TestAppContext) {
    let mut state = ready_state();
    state.set_tab(FindGamesTab::Players);
    let (fixture, visual) = open(cx, state);
    let mut request = ListPlayersRequest::new(PathBuf::new());
    request.text = Some("new".into());
    let due = {
        let mut state = fixture.state.borrow_mut();
        let start = std::time::Instant::now();
        state.schedule_players_search(request, start);
        state
            .take_due_players_search(start + kingfisher_app::find_games::FILTER_DELAY)
            .expect("due player search")
    };
    let (generation, _) = fixture.state.borrow_mut().begin_players(due);
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-player-row-0").is_some());
    fixture.state.borrow_mut().apply_players_page(
        generation,
        Ok(PlayerPage {
            rows: vec![PlayerRow {
                name: "New Player".into(),
                highest_rating: None,
                games: 1,
            }],
            total: 1,
            next: None,
        }),
    );
    refresh(&fixture, visual);
    assert!(visual.debug_bounds("find-player-row-0").is_some());
    assert!(fixture.state.borrow().players()[0].name == "New Player");
}

#[gpui::test]
async fn find_games_access_hands_out_shared_state_for_progress_updates(cx: &mut TestAppContext) {
    let mut state = FindGamesState::new(PathBuf::from("/tmp/games.duckdb"));
    let (generation, _) = state.begin_games(request());
    let rows: Vec<GameRow> = (0..50_000_u64).map(row).collect();
    assert!(state.apply_games_update(generation, FindGamesUpdate::Hits(rows)));
    let shared = Arc::new(state);
    let slot = Rc::new(RefCell::new(Arc::clone(&shared)));
    let reader = Rc::clone(&slot);
    let access = FindGamesAccess::new(move |_| Some(Arc::clone(&reader.borrow())));
    let first = cx.update(|cx| access.read(cx).expect("state"));
    assert!(Arc::ptr_eq(&first, &shared));
    let started = std::time::Instant::now();
    for step in 0..100_u64 {
        let mut next = (*slot.borrow()).as_ref().clone();
        next.apply_games_update(
            generation,
            FindGamesUpdate::Progress(FindGamesProgress {
                scanned: step,
                matched: 1,
            }),
        );
        *slot.borrow_mut() = Arc::new(next);
        let read = cx.update(|cx| access.read(cx).expect("state"));
        let expected = Arc::clone(&slot.borrow());
        assert!(Arc::ptr_eq(&read, &expected));
    }
    let elapsed = started.elapsed();
    eprintln!("100 progress updates with 50,000 rows took {elapsed:?}");
    assert!(elapsed < std::time::Duration::from_millis(500));
}
