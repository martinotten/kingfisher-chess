#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::redundant_clone,
    reason = "tests build fixtures and assert many cases in one place"
)]

use std::path::Path;

use duckdb::{Connection, params};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter,
};
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesPort, FindGamesRequest, GameId,
    GameOrder, GameSort, ListPlayersJob, ListPlayersRequest, ListTournamentsJob,
    ListTournamentsRequest, LoadGameJob, LoadGameRequest, PlayerSort, SortDirection,
    TournamentSort,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::parse_pgn;
use tempfile::tempdir;

use super::DuckDbFinder;
use crate::open_database::{OpenError, store_schema};
use crate::store_game::{self, StoredGame, StoredRow};

fn create_games(path: &Path, pgns: &[&str], with_index: bool) -> Vec<u32> {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, "Find", "").unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    let joined = pgns.join("\n\n");
    let stored_games: Vec<StoredGame> = parse_pgn(&joined)
        .into_iter()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .collect();
    let mut ids = Vec::new();
    let mut positions = Vec::new();
    for (index, stored) in stored_games.into_iter().enumerate() {
        let id = u32::try_from(index + 1).unwrap();
        ids.push(id);
        if with_index {
            for position in stored.positions().unwrap() {
                positions.push((position.hash, position.next_move, id));
            }
        }
        appender
            .append_row(params![
                id,
                stored.fingerprint,
                stored.white,
                stored.white_rating,
                stored.white_title,
                stored.black,
                stored.black_rating,
                stored.black_title,
                stored.event,
                stored.site,
                stored.round,
                stored.date,
                stored.date_key,
                stored.result(),
                stored.time_control,
                stored.ply_count,
                stored.start_fen,
                stored.moves,
                stored.tag_names,
                stored.tag_values,
                stored.movetext,
            ])
            .unwrap();
    }
    appender.flush().unwrap();
    drop(appender);
    if with_index {
        let mut positions_appender = store_schema::position_appender_for_test(&connection).unwrap();
        for (hash, next_move, game_id) in positions {
            positions_appender
                .append_row(params![
                    hash,
                    (next_move != 255).then_some(next_move),
                    game_id
                ])
                .unwrap();
        }
        positions_appender.flush().unwrap();
        connection
            .execute(
                "UPDATE db_info SET value = ? WHERE name = 'positions_through_game';",
                params![ids.last().copied().unwrap_or(0).to_string()],
            )
            .unwrap();
    }
    connection.execute_batch("CHECKPOINT;").unwrap();
    ids
}

fn request(database: &Path) -> FindGamesRequest {
    FindGamesRequest {
        database: database.to_path_buf(),
        filter: GameFilter::default(),
        condition: None,
        order: GameOrder::default(),
        after: None,
        limit: 100,
    }
}

fn run_find(
    request: &FindGamesRequest,
    cancel: &Cancel,
) -> Result<
    (
        kingfisher_app::find_games::FindGamesResult,
        Vec<FindGamesEvent>,
    ),
    FindGamesError,
> {
    let mut events = Vec::new();
    let result = DuckDbFinder::new().find_games(FindGamesJob {
        request,
        cancel,
        on_event: &mut |event| events.push(event),
    })?;
    Ok((result, events))
}

#[test]
fn filter_search_binds_names_dates_and_pages_by_cursor() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("filter.duckdb");
    create_games(
        &db,
        &[
            "[White \"Carlsen, Magnus\"]\n[Black \"Müller, Hans\"]\n[WhiteElo \"2850\"]\n[BlackElo \"2600\"]\n[Event \"Tata Steel\"]\n[Site \"Wijk aan Zee\"]\n[Date \"2024.??.??\"]\n[TimeControl \"300+3\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 *",
            "[White \"O'Brien, Pat\"]\n[Black \"100%_Player\"]\n[WhiteElo \"2400\"]\n[BlackElo \"2300\"]\n[Event \"Open\"]\n[Site \"Hall\"]\n[Date \"2024.06.15\"]\n[TimeControl \"60+0\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1",
            "[White \"Alice\"]\n[Black \"Bob\"]\n[WhiteElo \"2000\"]\n[BlackElo \"2100\"]\n[Event \"Club\"]\n[Site \"Room\"]\n[Date \"2023.01.02\"]\n[TimeControl \"30+0\"]\n[Result \"1/2-1/2\"]\n\n1. c4 {a searchable note} c5 *",
        ],
        false,
    );
    let mut filter = GameFilter::default();
    filter.players.push(PlayerFilter {
        name: Some("magnus carlsen".into()),
        colour: PlayerColour::Either,
        rating: None,
    });
    let mut req = request(&db);
    req.filter = filter;
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 1);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, FindGamesEvent::Count(1)))
    );
    let rows = hits(&events);
    assert_eq!(rows[0].white.as_deref(), Some("Carlsen, Magnus"));

    let mut filter = GameFilter::default();
    filter.players.push(PlayerFilter {
        name: Some("muller".into()),
        colour: PlayerColour::Black,
        rating: Some(kingfisher_app::filter_games::RatingRange {
            min: 2500,
            max: 2700,
        }),
    });
    req.filter = filter;
    assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 1);

    let mut both = GameFilter::default();
    for (name, colour) in [
        ("magnus carlsen", PlayerColour::White),
        ("muller", PlayerColour::Black),
    ] {
        both.players.push(PlayerFilter {
            name: Some(name.into()),
            colour,
            rating: None,
        });
    }
    req.filter = both;
    assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 1);

    for name in ["o'brien", "%_player", "100%_player"] {
        let mut filter = GameFilter::default();
        filter.players.push(PlayerFilter {
            name: Some(name.into()),
            colour: PlayerColour::Either,
            rating: None,
        });
        req.filter = filter;
        assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 1, "{name}");
    }
    let mut filter = GameFilter::default();
    filter.players.push(PlayerFilter {
        name: Some("x' OR 1=1 --".into()),
        colour: PlayerColour::Either,
        rating: None,
    });
    req.filter = filter;
    assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 0);

    let mut filter = GameFilter::default();
    filter.date_from = Some(PartialDate::parse("2024.06.01").unwrap());
    filter.date_to = Some(PartialDate::parse("2024.06.30").unwrap());
    req.filter = filter;
    assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 2);

    let mut filter = GameFilter::default();
    filter.result = Some(Outcome::BlackWins);
    filter.event = Some("Open".into());
    filter.site = Some("Hall".into());
    filter.time_control = Some("60+0".into());
    filter.min_plies = Some(2);
    filter.max_plies = Some(2);
    req.filter = filter;
    assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 1);

    let mut filter = GameFilter::default();
    filter.text = Some("searchable".into());
    req.filter = filter;
    assert_eq!(run_find(&req, &Cancel::new()).unwrap().0.total, 1);

    let mut req = request(&db);
    req.order = GameOrder {
        sort: GameSort::WhiteElo,
        direction: SortDirection::Descending,
    };
    req.limit = 2;
    let (first, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(first.returned, 2);
    let first_hits = hits(&events);
    assert_eq!(first_hits[0].id, GameId(1));
    assert_eq!(first_hits[1].id, GameId(2));
    req.after = first.next;
    let (second, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.returned, 1);
    assert_eq!(hits(&events)[0].id, GameId(3));
    for sort in [
        GameSort::Id,
        GameSort::Date,
        GameSort::BlackElo,
        GameSort::AverageElo,
        GameSort::PlyCount,
    ] {
        for direction in [SortDirection::Ascending, SortDirection::Descending] {
            req.after = None;
            req.order = GameOrder { sort, direction };
            let (result, events) = run_find(&req, &Cancel::new()).unwrap();
            assert_eq!(result.returned, hits(&events).len());
        }
    }
}

fn hits(events: &[FindGamesEvent]) -> Vec<kingfisher_app::find_games::GameRow> {
    events
        .iter()
        .filter_map(|event| match event {
            FindGamesEvent::Hits(rows) => Some(rows.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn lists_players_and_tournaments_with_text_and_cursor_paging() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("lists.duckdb");
    create_games(
        &db,
        &[
            "[White \"Carlsen, Magnus\"]\n[Black \"Müller\"]\n[WhiteElo \"2850\"]\n[BlackElo \"2600\"]\n[Event \"Tata Steel\"]\n\n1. e4 *",
            "[White \"Müller\"]\n[Black \"Carlsen, Magnus\"]\n[WhiteElo \"2680\"]\n[BlackElo \"2860\"]\n[Event \"Tata Steel\"]\n\n1. d4 *",
            "[White \"O'Brien\"]\n[Black \"100%_Player\"]\n[WhiteElo \"2200\"]\n[Event \"Open %_\"]\n\n1. c4 *",
        ],
        false,
    );
    let mut request = ListPlayersRequest::new(db.clone());
    request.sort = PlayerSort::Rating;
    let page = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(page.total, 4);
    assert_eq!(page.rows[0].name, "Carlsen, Magnus");
    assert_eq!(page.rows[0].highest_rating, Some(2860));
    assert_eq!(page.rows[0].games, 2);
    request.text = Some("magnus carlsen".into());
    let page = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(page.total, 1);
    request.text = Some("muller".into());
    let page = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].name, "Müller");
    request.text = Some("o'brien".into());
    let page = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(page.total, 1);
    request.text = Some("%_".into());
    let page = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(page.total, 1);

    let mut request = ListTournamentsRequest::new(db.clone());
    request.sort = TournamentSort::Name;
    request.direction = SortDirection::Ascending;
    request.limit = 1;
    let first = DuckDbFinder::new()
        .list_tournaments(ListTournamentsJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(first.total, 2);
    assert_eq!(first.rows[0].name, "Open %_");
    request.after = first.next;
    let second = DuckDbFinder::new()
        .list_tournaments(ListTournamentsJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(second.rows.len(), 1);
    assert_eq!(second.rows[0].name, "Tata Steel");
    request.text = Some("tata".into());
    request.after = None;
    let filtered = DuckDbFinder::new()
        .list_tournaments(ListTournamentsJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.rows[0].games, 2);
    for (sort, direction) in [
        (PlayerSort::Name, SortDirection::Ascending),
        (PlayerSort::Rating, SortDirection::Ascending),
        (PlayerSort::Games, SortDirection::Descending),
    ] {
        let mut paged = ListPlayersRequest::new(db.clone());
        paged.sort = sort;
        paged.direction = direction;
        paged.limit = 1;
        let mut seen = Vec::new();
        loop {
            let page = DuckDbFinder::new()
                .list_players(ListPlayersJob {
                    request: &paged,
                    cancel: &Cancel::new(),
                })
                .unwrap();
            assert_eq!(page.total, 4);
            if page.rows.is_empty() {
                break;
            }
            seen.extend(page.rows.iter().map(|row| row.name.clone()));
            if page.rows.len() < paged.limit {
                break;
            }
            paged.after = page.next;
        }
        assert_eq!(seen.len(), 4);
    }
    for direction in [SortDirection::Ascending, SortDirection::Descending] {
        let mut paged = ListTournamentsRequest::new(db.clone());
        paged.sort = TournamentSort::Games;
        paged.direction = direction;
        paged.limit = 1;
        let first = DuckDbFinder::new()
            .list_tournaments(ListTournamentsJob {
                request: &paged,
                cancel: &Cancel::new(),
            })
            .unwrap();
        paged.after = first.next;
        let second = DuckDbFinder::new()
            .list_tournaments(ListTournamentsJob {
                request: &paged,
                cancel: &Cancel::new(),
            })
            .unwrap();
        assert_eq!(second.rows.len(), 1);
    }
}

#[test]
fn load_game_returns_a_tree_and_reports_missing_ids() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("load.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 {note} e5 *"], false);
    let request = LoadGameRequest {
        database: db,
        id: GameId(1),
    };
    let tree = DuckDbFinder::new()
        .load_game(LoadGameJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(tree.main_line().count(), 3);
    let missing = LoadGameRequest {
        database: request.database,
        id: GameId(99),
    };
    assert_eq!(
        DuckDbFinder::new().load_game(LoadGameJob {
            request: &missing,
            cancel: &Cancel::new()
        }),
        Err(FindGamesError::GameNotFound(GameId(99)))
    );
}

#[test]
fn condition_search_finds_start_never_and_every_game() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("conditions.duckdb");
    create_games(
        &db,
        &[
            "[White \"A\"]\n\n1. e4 e5 *",
            "[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n1... e5 *",
            "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n\n1. e4 *",
            "[White \"D\"]\n\n1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 *",
        ],
        false,
    );
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(shakmaty::Chess::new()));
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 2);
    let rows = hits(&events);
    let first = rows.iter().find(|row| row.id == GameId(1)).unwrap();
    assert_eq!(first.matched_ply, Some(0));
    let repeated_start = rows.iter().find(|row| row.id == GameId(4)).unwrap();
    assert_eq!(repeated_start.matched_ply, Some(0));

    let mut impossible = request(&db);
    let position = kingfisher_domain::parse_pgn::parse_game("1. h3 h6 2. g4 g5 *")
        .tree
        .main_line()
        .last()
        .map(|id| {
            kingfisher_domain::parse_pgn::parse_game("1. h3 h6 2. g4 g5 *")
                .tree
                .node(id)
                .unwrap()
                .position()
                .clone()
        })
        .unwrap();
    impossible.condition = Some(BoardCondition::Exact(position));
    assert_eq!(run_find(&impossible, &Cancel::new()).unwrap().0.total, 0);

    let mut every = request(&db);
    every.condition = Some(BoardCondition::Pieces(Default::default()));
    let (result, events) = run_find(&every, &Cancel::new()).unwrap();
    assert_eq!(result.total, 4);
    assert_eq!(hits(&events).len(), 4);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, FindGamesEvent::Progress(_)))
    );

    let repeated = kingfisher_domain::parse_pgn::parse_game("1. Nf3 Nf6 *")
        .tree
        .main_line()
        .last()
        .map(|id| {
            kingfisher_domain::parse_pgn::parse_game("1. Nf3 Nf6 *")
                .tree
                .node(id)
                .unwrap()
                .position()
                .clone()
        })
        .unwrap();
    let mut repeated_req = request(&db);
    repeated_req.condition = Some(BoardCondition::Exact(repeated));
    let (result, events) = run_find(&repeated_req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 1);
    assert_eq!(hits(&events)[0].id, GameId(4));
    assert_eq!(hits(&events)[0].matched_ply, Some(2));

    let mut ordered = request(&db);
    ordered.condition = Some(BoardCondition::Pieces(Default::default()));
    ordered.order = GameOrder {
        sort: GameSort::WhiteElo,
        direction: SortDirection::Descending,
    };
    ordered.limit = 2;
    let (result, events) = run_find(&ordered, &Cancel::new()).unwrap();
    assert_eq!(result.total, 4);
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(4), GameId(3)]
    );
}

#[test]
fn cancelling_after_the_page_rows_stops_before_the_count() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("cancel-page.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    let cancel = Cancel::new();
    let mut counted = false;
    let outcome = DuckDbFinder::new().find_games(FindGamesJob {
        request: &request(&db),
        cancel: &cancel,
        on_event: &mut |event| {
            if matches!(event, FindGamesEvent::Hits(_)) {
                cancel.cancel();
            }
            if matches!(event, FindGamesEvent::Count(_)) {
                counted = true;
            }
        },
    });
    assert!(matches!(outcome, Err(FindGamesError::Cancelled)));
    assert!(!counted);
}

fn append_stored_pgn(path: &Path, pgn: &str, id: u32) {
    let connection = Connection::open(path).unwrap();
    let stored = parse_pgn(pgn)
        .into_iter()
        .next()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    append_stored(&mut appender, &stored, id);
    appender.flush().unwrap();
    drop(appender);
    connection.execute_batch("CHECKPOINT;").unwrap();
}

fn append_stored(appender: &mut duckdb::Appender<'_>, stored: &StoredGame, id: u32) {
    appender
        .append_row(params![
            id,
            stored.fingerprint,
            stored.white,
            stored.white_rating,
            stored.white_title,
            stored.black,
            stored.black_rating,
            stored.black_title,
            stored.event,
            stored.site,
            stored.round,
            stored.date,
            stored.date_key,
            stored.result(),
            stored.time_control,
            stored.ply_count,
            stored.start_fen,
            stored.moves,
            stored.tag_names,
            stored.tag_values,
            stored.movetext,
        ])
        .unwrap();
}

#[test]
fn equal_sort_keys_page_through_ten_thousand_games() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("equal.duckdb");
    let connection = Connection::open(&db).unwrap();
    store_schema::create_schema(&connection, "Equal", "").unwrap();
    let stored = parse_pgn("[White \"P\"]\n[Black \"Q\"]\n[WhiteElo \"2500\"]\n[BlackElo \"2500\"]\n[Date \"2024.01.01\"]\n\n1. e4 *")
        .into_iter()
        .next()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    for id in 1..=10_000_u32 {
        append_stored(&mut appender, &stored, id);
    }
    appender.flush().unwrap();
    drop(appender);
    connection.execute_batch("CHECKPOINT;").unwrap();
    let mut req = request(&db);
    req.order = GameOrder {
        sort: GameSort::WhiteElo,
        direction: SortDirection::Descending,
    };
    req.limit = 1_000;
    let mut seen = Vec::new();
    loop {
        let (result, events) = run_find(&req, &Cancel::new()).unwrap();
        assert_eq!(result.total, 10_000);
        let rows = hits(&events);
        if rows.is_empty() {
            break;
        }
        seen.extend(rows.iter().map(|row| row.id));
        if rows.len() < req.limit {
            break;
        }
        req.after = result.next;
    }
    assert_eq!(seen.len(), 10_000);
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 10_000);
    assert_eq!(seen[0], GameId(10_000));
    assert_eq!(seen[9_999], GameId(1));
}

#[test]
fn paging_keeps_its_snapshot_when_games_are_added() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("added.duckdb");
    create_games(
        &db,
        &[
            "[White \"A\"]\n\n1. e4 *",
            "[White \"B\"]\n\n1. d4 *",
            "[White \"C\"]\n\n1. c4 *",
        ],
        false,
    );
    let mut req = request(&db);
    req.limit = 2;
    let (first, first_events) = run_find(&req, &Cancel::new()).unwrap();
    let first_rows = hits(&first_events);
    assert_eq!(
        first_rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(3), GameId(2)]
    );
    assert_eq!(first.total, 3);
    append_stored_pgn(&db, "[White \"D\"]\n\n1. f4 *", 4);
    req.after = first.next;
    let (second, second_events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.total, 4);
    assert_eq!(
        hits(&second_events)
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [GameId(1)]
    );
    req.after = None;
    let (fresh, fresh_events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(
        hits(&fresh_events)
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [GameId(4), GameId(3)]
    );
    assert_eq!(fresh.total, 4);
}

#[test]
fn empty_newer_fen_and_chess960_databases_are_searchable() {
    let dir = tempdir().unwrap();
    let empty = dir.path().join("empty.duckdb");
    create_games(&empty, &[], false);
    let (result, events) = run_find(&request(&empty), &Cancel::new()).unwrap();
    assert_eq!(result.total, 0);
    assert!(hits(&events).is_empty());
    let mut empty_condition = request(&empty);
    empty_condition.condition = Some(BoardCondition::Pieces(Default::default()));
    let (result, events) = run_find(&empty_condition, &Cancel::new()).unwrap();
    assert_eq!(result.total, 0);
    assert!(hits(&events).is_empty());
    let players = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &ListPlayersRequest::new(empty.clone()),
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(players.total, 0);
    let tournaments = DuckDbFinder::new()
        .list_tournaments(ListTournamentsJob {
            request: &ListTournamentsRequest::new(empty.clone()),
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(tournaments.total, 0);
    assert_eq!(
        DuckDbFinder::new().load_game(LoadGameJob {
            request: &LoadGameRequest {
                database: empty,
                id: GameId(1)
            },
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::GameNotFound(GameId(1)))
    );

    let db = dir.path().join("newer.duckdb");
    let fen = "[White \"A\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n1... e5 *";
    let chess960 = "[White \"B\"]\n[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n\n1. e4 *";
    create_games(&db, &[fen, chess960], false);
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch(
                "UPDATE db_info SET value = '2' WHERE name = 'format_version'; CHECKPOINT;",
            )
            .unwrap();
    }
    let fen_pos = kingfisher_domain::parse_pgn::parse_game(fen)
        .tree
        .start()
        .position()
        .clone();
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(fen_pos));
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 1);
    assert_eq!(hits(&events)[0].matched_ply, Some(0));
    let chess960_pos = kingfisher_domain::parse_pgn::parse_game(chess960)
        .tree
        .start()
        .position()
        .clone();
    req.condition = Some(BoardCondition::Exact(chess960_pos.clone()));
    let (result, _) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 1);
    let loaded = DuckDbFinder::new()
        .load_game(LoadGameJob {
            request: &LoadGameRequest {
                database: db.clone(),
                id: GameId(2),
            },
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(loaded.start().position(), &chess960_pos);
    let players = DuckDbFinder::new()
        .list_players(ListPlayersJob {
            request: &ListPlayersRequest::new(db),
            cancel: &Cancel::new(),
        })
        .unwrap();
    assert_eq!(players.total, 2);
}

#[test]
fn cancellation_interrupts_a_running_condition_search() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("cancel-search.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    let long = "[White \"A\"]\n\n1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Ng1 Ng8 5. Nf3 Nf6 6. Ng1 Ng8 7. Nf3 Nf6 8. Ng1 Ng8 *";
    let stored = parse_pgn(long)
        .into_iter()
        .next()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .unwrap();
    let connection = Connection::open(&db).unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    for id in 2..=1_000_u32 {
        append_stored(&mut appender, &stored, id);
    }
    appender.flush().unwrap();
    drop(appender);
    connection.execute_batch("CHECKPOINT;").unwrap();
    let never = kingfisher_domain::parse_pgn::parse_game("1. c4 c5 2. g4 g5 *")
        .tree
        .main_line()
        .last()
        .map(|id| {
            kingfisher_domain::parse_pgn::parse_game("1. c4 c5 2. g4 g5 *")
                .tree
                .node(id)
                .unwrap()
                .position()
                .clone()
        })
        .unwrap();
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(never));
    let cancel = Cancel::new();
    let started = std::time::Instant::now();
    let mut cancelled = false;
    let outcome = DuckDbFinder::new().find_games(FindGamesJob {
        request: &req,
        cancel: &cancel,
        on_event: &mut |event| {
            if matches!(event, FindGamesEvent::Progress(_)) && !cancelled {
                cancelled = true;
                cancel.cancel();
            }
        },
    });
    assert!(cancelled);
    assert_eq!(outcome, Err(FindGamesError::Cancelled));
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn condition_results_are_emitted_in_bounded_batches() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("batches.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    let stored = parse_pgn("[White \"B\"]\n\n1. d4 *")
        .into_iter()
        .next()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .unwrap();
    let connection = Connection::open(&db).unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    for id in 2..=400_u32 {
        append_stored(&mut appender, &stored, id);
    }
    appender.flush().unwrap();
    drop(appender);
    connection.execute_batch("CHECKPOINT;").unwrap();
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Pieces(Default::default()));
    req.limit = 300;
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 400);
    assert_eq!(result.returned, 300);
    let batch_sizes: Vec<usize> = events
        .iter()
        .filter_map(|event| match event {
            FindGamesEvent::Hits(rows) => Some(rows.len()),
            _ => None,
        })
        .collect();
    assert!(batch_sizes.len() > 1);
    assert_eq!(batch_sizes.iter().sum::<usize>(), 300);
    assert!(batch_sizes.iter().all(|size| *size <= 256));
    req.after = result.next;
    let (second, second_events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.total, 400);
    assert_eq!(second.returned, 100);
    assert_eq!(second.next, None);
    assert_eq!(hits(&second_events).len(), 100);
    req.after = None;
    req.limit = 2;
    req.order = GameOrder {
        sort: GameSort::Id,
        direction: SortDirection::Ascending,
    };
    let (first, first_events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(
        hits(&first_events)
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [GameId(1), GameId(2)]
    );
    req.after = first.next;
    let (second, second_events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(
        hits(&second_events)
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [GameId(3), GameId(4)]
    );
    assert_eq!(second.returned, 2);
    let empty_player = crate::filter_games::build_game_filter(
        &GameFilter {
            players: vec![PlayerFilter::default()],
            ..GameFilter::default()
        },
        "",
    );
    assert!(empty_player.clauses[0].contains("TRUE"));
}

#[test]
fn id_chunks_cover_sparse_game_ids_in_both_directions() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("sparse.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    append_stored_pgn(&db, "[White \"B\"]\n\n1. d4 *", 100_000);
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Pieces(Default::default()));
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 2);
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(100_000), GameId(1)]
    );
    req.order = GameOrder {
        sort: GameSort::Id,
        direction: SortDirection::Ascending,
    };
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, 2);
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(1), GameId(100_000)]
    );
}

fn damaged_database(path: &Path, with_games: bool) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);\
             INSERT INTO db_info VALUES ('format_version', '1'), ('positions_through_game', '0');",
        )
        .unwrap();
    if with_games {
        connection
            .execute_batch(
                "CREATE TABLE games (id UINTEGER NOT NULL); INSERT INTO games VALUES (1);",
            )
            .unwrap();
    }
    connection.execute_batch("CHECKPOINT;").unwrap();
}

#[test]
fn open_and_search_errors_map_to_each_variant() {
    let path = Path::new("/tmp/find");
    let cases = [
        (
            OpenError::NotFound(path.to_path_buf()),
            FindGamesError::DatabaseNotFound(path.to_path_buf()),
        ),
        (
            OpenError::NotAFile(path.to_path_buf()),
            FindGamesError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::NotADatabase(path.to_path_buf()),
            FindGamesError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::EmptyFile(path.to_path_buf()),
            FindGamesError::EmptyDatabaseFile(path.to_path_buf()),
        ),
        (
            OpenError::OlderFormat(path.to_path_buf()),
            FindGamesError::OlderFormat(path.to_path_buf()),
        ),
        (
            OpenError::InvalidFormat(path.to_path_buf()),
            FindGamesError::OlderFormat(path.to_path_buf()),
        ),
        (
            OpenError::Locked(path.to_path_buf()),
            FindGamesError::Locked(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnlyFolder(path.to_path_buf()),
            FindGamesError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnly(path.to_path_buf()),
            FindGamesError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::DiskFull(path.to_path_buf()),
            FindGamesError::DiskFull(path.to_path_buf()),
        ),
        (
            OpenError::Failed(path.to_path_buf(), "detail".into()),
            FindGamesError::DatabaseFailed("detail".into()),
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(
            super::search_database::map_open_error(path, &source),
            expected
        );
    }
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.duckdb");
    assert!(matches!(
        run_find(&request(&missing), &Cancel::new()),
        Err(FindGamesError::DatabaseNotFound(_))
    ));
    let no_games = dir.path().join("no-games.duckdb");
    damaged_database(&no_games, false);
    assert!(matches!(
        run_find(&request(&no_games), &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let bad = dir.path().join("bad-games.duckdb");
    damaged_database(&bad, true);
    assert!(matches!(
        run_find(&request(&bad), &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let mut condition = request(&bad);
    condition.condition = Some(BoardCondition::Pieces(Default::default()));
    assert!(matches!(
        run_find(&condition, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    assert!(matches!(
        DuckDbFinder::new().list_players(ListPlayersJob {
            request: &ListPlayersRequest::new(bad.clone()),
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    assert!(matches!(
        DuckDbFinder::new().list_tournaments(ListTournamentsJob {
            request: &ListTournamentsRequest::new(bad.clone()),
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    assert!(matches!(
        DuckDbFinder::new().load_game(LoadGameJob {
            request: &LoadGameRequest {
                database: bad,
                id: GameId(1),
            },
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::DatabaseFailed(_))
    ));
}

#[test]
fn damaged_rows_and_overflow_ids_are_reported() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("damaged-row.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 e5 *"], false);
    let missing = LoadGameRequest {
        database: db.clone(),
        id: GameId(u64::from(u32::MAX) + 1),
    };
    assert_eq!(
        DuckDbFinder::new().load_game(LoadGameJob {
            request: &missing,
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::GameNotFound(missing.id))
    );
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute(
                "UPDATE games SET moves = ? WHERE id = 1;",
                params![vec![250_u8]],
            )
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let broken = LoadGameRequest {
        database: db.clone(),
        id: GameId(1),
    };
    assert!(matches!(
        DuckDbFinder::new().load_game(LoadGameJob {
            request: &broken,
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Pieces(Default::default()));
    assert!(matches!(
        run_find(&req, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
}

#[test]
fn oversized_page_sizes_fail_at_query_time() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("limits.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    let mut req = request(&db);
    req.limit = usize::MAX;
    assert!(matches!(
        run_find(&req, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let mut players = ListPlayersRequest::new(db.clone());
    players.limit = usize::MAX;
    assert!(matches!(
        DuckDbFinder::new().list_players(ListPlayersJob {
            request: &players,
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let mut tournaments = ListTournamentsRequest::new(db);
    tournaments.limit = usize::MAX;
    assert!(matches!(
        DuckDbFinder::new().list_tournaments(ListTournamentsJob {
            request: &tournaments,
            cancel: &Cancel::new(),
        }),
        Err(FindGamesError::DatabaseFailed(_))
    ));
}

fn stored_row_for_condition(pgn: &str) -> StoredRow {
    let stored = parse_pgn(pgn)
        .into_iter()
        .next()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .unwrap();
    StoredRow {
        columns: stored.columns_value(),
        moves: stored.moves,
        tag_names: stored.tag_names,
        tag_values: stored.tag_values,
        movetext: stored.movetext,
    }
}

#[test]
fn internal_queries_convert_engine_errors_and_cancellation() {
    use super::query_condition::{CandidateRow, ScanState, SearchQuery, match_chunk, scan_query};
    use super::query_page::query_count;
    use super::search_database::open_search;

    let dir = tempdir().unwrap();
    let db = dir.path().join("internal.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    let search = open_search(&db).unwrap();
    let req = request(&db);
    let cancel = Cancel::new();
    let mut events = Vec::new();
    let mut on_event = |event| events.push(event);
    let mut job = FindGamesJob {
        request: &req,
        cancel: &cancel,
        on_event: &mut on_event,
    };
    {
        let mut state = ScanState {
            scanned: 0,
            total: 0,
            returned: 0,
            next: None,
            pending: Vec::new(),
        };
        let bad_query = SearchQuery {
            sql: "SELECT ?;".into(),
            params: Vec::new(),
        };
        assert!(matches!(
            scan_query(&search, &mut job, &bad_query, &mut state),
            Err(FindGamesError::DatabaseFailed(_))
        ));
        let row = stored_row_for_condition("1. e4 *");
        let chunk: Vec<CandidateRow> = (1..=40)
            .map(|id| CandidateRow {
                id,
                sort_key: i64::from(id),
                start_fen: row.columns.start_fen.clone(),
                moves: row.moves.clone(),
                tag_names: row.tag_names.clone(),
                tag_values: row.tag_values.clone(),
            })
            .collect();
        cancel.cancel();
        assert!(matches!(
            match_chunk(&chunk, &BoardCondition::Pieces(Default::default()), &cancel),
            Err(FindGamesError::Cancelled)
        ));
    }
    assert!(events.is_empty());
    search
        .connection
        .execute_batch("DROP TABLE games;")
        .unwrap();
    assert!(matches!(
        query_count(&search, &req, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let bad_db = dir.path().join("bad-list.duckdb");
    damaged_database(&bad_db, true);
    let bad_search = open_search(&bad_db).unwrap();
    let players = ListPlayersRequest::new(bad_db.clone());
    assert!(matches!(
        super::list_players::query_players(&bad_search, &players, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let tournaments = ListTournamentsRequest::new(bad_db);
    assert!(matches!(
        super::list_tournaments::query_tournaments(&bad_search, &tournaments, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
}
