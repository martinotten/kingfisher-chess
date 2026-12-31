#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::redundant_clone,
    reason = "tests build fixtures and assert many cases in one place"
)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use duckdb::{Connection, params};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter,
};
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesPort, FindGamesRequest, GameCursor,
    GameId, GameOrder, GameSort, ListPlayersJob, ListPlayersRequest, ListTournamentsJob,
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
        let mut positions_appender = store_schema::position_appender(&connection).unwrap();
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

// Read-only tests that use the same trivial database share one imported fixture per test binary.
struct SharedFixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn shared_simple_db() -> &'static Path {
    static SHARED: OnceLock<SharedFixture> = OnceLock::new();
    &SHARED
        .get_or_init(|| {
            let dir = tempdir().unwrap();
            let path = dir.path().join("shared-simple.duckdb");
            create_games(&path, &["[White \"A\"]\n\n1. e4 *"], false);
            SharedFixture { _dir: dir, path }
        })
        .path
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
    let search = super::search_database::open_search(&db).unwrap();
    let mut filter = GameFilter::default();
    filter.players.push(PlayerFilter {
        name: Some("magnus carlsen".into()),
        colour: PlayerColour::Either,
        rating: None,
    });
    let mut req = request(&db);
    req.filter = filter;
    let (result, events) = run_find_with_search(&search, &req, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(1));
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
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(1)
    );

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
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(1)
    );

    for name in ["o'brien", "%_player", "100%_player"] {
        let mut filter = GameFilter::default();
        filter.players.push(PlayerFilter {
            name: Some(name.into()),
            colour: PlayerColour::Either,
            rating: None,
        });
        req.filter = filter;
        assert_eq!(
            run_find_with_search(&search, &req, &Cancel::new())
                .unwrap()
                .0
                .total,
            Some(1),
            "{name}"
        );
    }
    let mut filter = GameFilter::default();
    filter.players.push(PlayerFilter {
        name: Some("x' OR 1=1 --".into()),
        colour: PlayerColour::Either,
        rating: None,
    });
    req.filter = filter;
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(0)
    );

    let mut filter = GameFilter::default();
    filter.date_from = Some(PartialDate::parse("2024.06.01").unwrap());
    filter.date_to = Some(PartialDate::parse("2024.06.30").unwrap());
    req.filter = filter;
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(2)
    );

    let mut filter = GameFilter::default();
    filter.result = Some(Outcome::BlackWins);
    filter.event = Some("Open".into());
    filter.site = Some("Hall".into());
    filter.time_control = Some("60+0".into());
    filter.min_plies = Some(2);
    filter.max_plies = Some(2);
    req.filter = filter;
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(1)
    );

    let mut filter = GameFilter::default();
    filter.text = Some("searchable".into());
    req.filter = filter;
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(1)
    );

    let mut annotated_moves = GameFilter::default();
    annotated_moves.text = Some("c4 c5".into());
    req.filter = annotated_moves;
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(1)
    );

    let mut plain_moves = GameFilter::default();
    plain_moves.text = Some("e4 e5".into());
    req.filter = plain_moves;
    assert_eq!(
        run_find_with_search(&search, &req, &Cancel::new())
            .unwrap()
            .0
            .total,
        Some(0)
    );

    let mut req = request(&db);
    req.order = GameOrder {
        sort: GameSort::WhiteElo,
        direction: SortDirection::Descending,
    };
    req.limit = 2;
    let (first, events) = run_find_with_search(&search, &req, &Cancel::new()).unwrap();
    assert_eq!(first.returned, 2);
    let first_hits = hits(&events);
    assert_eq!(first_hits[0].id, GameId(1));
    assert_eq!(first_hits[1].id, GameId(2));
    req.after = first.next;
    let (second, events) = run_find_with_search(&search, &req, &Cancel::new()).unwrap();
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
            let (result, events) = run_find_with_search(&search, &req, &Cancel::new()).unwrap();
            assert_eq!(result.returned, hits(&events).len());
        }
    }
}

// Bulk page-walk matrices reuse one snapshot view; per-call open and handle release are covered separately.
fn run_find_with_search(
    search: &super::search_database::SearchDatabase,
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
    let result = super::find_games_with_search(
        search,
        FindGamesJob {
            request,
            cancel,
            on_event: &mut |event| events.push(event),
        },
    )?;
    Ok((result, events))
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
    let search = super::search_database::open_search(&db).unwrap();
    let mut request = ListPlayersRequest::new(db.clone());
    request.sort = PlayerSort::Rating;
    let page =
        super::list_players::run_players_with_search(&search, &request, &Cancel::new()).unwrap();
    assert_eq!(page.total, 4);
    assert_eq!(page.rows[0].name, "Carlsen, Magnus");
    assert_eq!(page.rows[0].highest_rating, Some(2860));
    assert_eq!(page.rows[0].games, 2);
    request.text = Some("magnus carlsen".into());
    let page =
        super::list_players::run_players_with_search(&search, &request, &Cancel::new()).unwrap();
    assert_eq!(page.total, 1);
    request.text = Some("muller".into());
    let page =
        super::list_players::run_players_with_search(&search, &request, &Cancel::new()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].name, "Müller");
    request.text = Some("o'brien".into());
    let page =
        super::list_players::run_players_with_search(&search, &request, &Cancel::new()).unwrap();
    assert_eq!(page.total, 1);
    request.text = Some("%_".into());
    let page =
        super::list_players::run_players_with_search(&search, &request, &Cancel::new()).unwrap();
    assert_eq!(page.total, 1);

    let mut request = ListTournamentsRequest::new(db.clone());
    request.sort = TournamentSort::Name;
    request.direction = SortDirection::Ascending;
    request.limit = 1;
    let first =
        super::list_tournaments::run_tournaments_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(first.total, 2);
    assert_eq!(first.rows[0].name, "Open %_");
    request.after = first.next;
    let second =
        super::list_tournaments::run_tournaments_with_search(&search, &request, &Cancel::new())
            .unwrap();
    assert_eq!(second.rows.len(), 1);
    assert_eq!(second.rows[0].name, "Tata Steel");
    request.text = Some("tata".into());
    request.after = None;
    let filtered =
        super::list_tournaments::run_tournaments_with_search(&search, &request, &Cancel::new())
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
            let page =
                super::list_players::run_players_with_search(&search, &paged, &Cancel::new())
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
        let first =
            super::list_tournaments::run_tournaments_with_search(&search, &paged, &Cancel::new())
                .unwrap();
        paged.after = first.next;
        let second =
            super::list_tournaments::run_tournaments_with_search(&search, &paged, &Cancel::new())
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
    assert_eq!(result.total, Some(2));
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
    assert_eq!(
        run_find(&impossible, &Cancel::new()).unwrap().0.total,
        Some(0)
    );

    let mut every = request(&db);
    every.condition = Some(BoardCondition::Pieces(Default::default()));
    let (result, events) = run_find(&every, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(4));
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
    assert_eq!(result.total, Some(1));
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
    assert_eq!(result.total, Some(4));
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(4), GameId(3)]
    );
}

#[test]
fn cancelling_after_the_page_rows_stops_before_the_count() {
    let db = shared_simple_db();
    let cancel = Cancel::new();
    let mut counted = false;
    let outcome = DuckDbFinder::new().find_games(FindGamesJob {
        request: &request(db),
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
    let search = super::search_database::open_search(&db).unwrap();
    let mut req = request(&db);
    req.order = GameOrder {
        sort: GameSort::WhiteElo,
        direction: SortDirection::Descending,
    };
    req.limit = 1_000;
    let mut seen = Vec::new();
    loop {
        let (result, events) = run_find_with_search(&search, &req, &Cancel::new()).unwrap();
        if req.after.is_none() {
            assert_eq!(result.total, Some(10_000));
        } else {
            assert_eq!(result.total, None);
        }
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
    assert_eq!(first.total, Some(3));
    append_stored_pgn(&db, "[White \"D\"]\n\n1. f4 *", 4);
    req.after = first.next;
    let (second, second_events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.total, None);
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
    assert_eq!(fresh.total, Some(4));
}

#[test]
fn empty_newer_fen_and_chess960_databases_are_searchable() {
    let dir = tempdir().unwrap();
    let empty = dir.path().join("empty.duckdb");
    create_games(&empty, &[], false);
    let (result, events) = run_find(&request(&empty), &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(0));
    assert!(hits(&events).is_empty());
    let mut empty_condition = request(&empty);
    empty_condition.condition = Some(BoardCondition::Pieces(Default::default()));
    let (result, events) = run_find(&empty_condition, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(0));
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
    assert_eq!(result.total, Some(1));
    assert_eq!(hits(&events)[0].matched_ply, Some(0));
    let chess960_pos = kingfisher_domain::parse_pgn::parse_game(chess960)
        .tree
        .start()
        .position()
        .clone();
    req.condition = Some(BoardCondition::Exact(chess960_pos.clone()));
    let (result, _) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(1));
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
    assert_eq!(result.total, Some(400));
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
    assert_eq!(second.total, None);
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
        kingfisher_app::filter_games::FoldMode::Ascii,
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
    assert_eq!(result.total, Some(2));
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(100_000), GameId(1)]
    );
    req.order = GameOrder {
        sort: GameSort::Id,
        direction: SortDirection::Ascending,
    };
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(2));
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
    let db = shared_simple_db().to_path_buf();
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
    use super::query_condition::{
        CandidateRow, ConditionSearch, ReplayFieldsOwned, ScanState, SearchQuery,
    };
    use super::query_page::query_count;
    use super::search_database::{SearchDatabase, open_search};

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
        let condition = BoardCondition::Pieces(Default::default());
        let scan = ConditionSearch {
            search: &search,
            condition: &condition,
        };
        let mut state = ScanState::default();
        let bad_query = SearchQuery {
            sql: "SELECT ?;".into(),
            params: Vec::new(),
        };
        assert!(matches!(
            scan.scan_query(&mut job, &bad_query, &mut state),
            Err(FindGamesError::DatabaseFailed(_))
        ));
        let row = stored_row_for_condition("1. e4 *");
        let chunk: Vec<CandidateRow> = (1..=40)
            .map(|id| CandidateRow {
                id,
                sort_key: i64::from(id),
                replay: ReplayFieldsOwned {
                    start_fen: row.columns.start_fen.clone(),
                    moves: row.moves.clone(),
                    tag_names: row.tag_names.clone(),
                    tag_values: row.tag_values.clone(),
                },
            })
            .collect();
        cancel.cancel();
        assert!(matches!(
            scan.match_chunk(&chunk, &cancel),
            Err(FindGamesError::Cancelled)
        ));
    }
    assert!(events.is_empty());
    drop(search);
    let damaged = Connection::open(&db).unwrap();
    damaged
        .execute_batch("DROP TABLE games; CHECKPOINT;")
        .unwrap();
    let bad_search = SearchDatabase {
        _lease: None,
        connection: Connection::open(&db).unwrap(),
        cutoff: 1,
        boundary: 0,
        fold: kingfisher_app::filter_games::FoldMode::Ascii,
    };
    assert!(matches!(
        query_count(&bad_search, &req, &Cancel::new(), None),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let bad_players_db = dir.path().join("bad-players.duckdb");
    create_games(&bad_players_db, &["[White \"A\"]\n\n1. e4 *"], false);
    {
        let connection = Connection::open(&bad_players_db).unwrap();
        connection
            .execute_batch("ALTER TABLE games DROP COLUMN white_rating; CHECKPOINT;")
            .unwrap();
    }
    let bad_players = open_search(&bad_players_db).unwrap();
    let players = ListPlayersRequest::new(bad_players_db);
    assert!(matches!(
        super::list_players::query_players(&bad_players, &players, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
    let bad_tournaments_db = dir.path().join("bad-tournaments.duckdb");
    create_games(&bad_tournaments_db, &["[White \"A\"]\n\n1. e4 *"], false);
    {
        let connection = Connection::open(&bad_tournaments_db).unwrap();
        connection
            .execute_batch(
                "UPDATE db_info SET value = 'ascii' WHERE name = 'search_fold'; \
                 ALTER TABLE games DROP COLUMN event; CHECKPOINT;",
            )
            .unwrap();
    }
    let bad_tournaments = open_search(&bad_tournaments_db).unwrap();
    let tournaments = ListTournamentsRequest::new(bad_tournaments_db);
    assert!(matches!(
        super::list_tournaments::query_tournaments(&bad_tournaments, &tournaments, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
}

#[test]
fn exact_count_covers_games_before_and_behind_a_partial_index_boundary() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("partial-index-exact.duckdb");
    create_games(
        &db,
        &[
            "[White \"A\"]\n\n1. e4 *",
            "[White \"B\"]\n\n1. e4 *",
            "[White \"C\"]\n\n1. e4 *",
        ],
        true,
    );
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute(
                "UPDATE db_info SET value = '1' WHERE name = 'positions_through_game';",
                [],
            )
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(position_after("1. e4 *")));
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(3));
    assert_eq!(hits(&events).len(), 3);
}

#[test]
fn exact_key_batches_continue_when_index_candidates_do_not_confirm() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("fake-exact-candidate.duckdb");
    create_games(
        &db,
        &[
            "[White \"A\"]\n\n1. e4 *",
            "[White \"B\"]\n\n1. d4 *",
            "[White \"C\"]\n\n1. e4 *",
        ],
        true,
    );
    let target = position_after("1. e4 *");
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute(
                "INSERT INTO positions (hash, next_move, game_id) VALUES (?, 255, 2);",
                params![store_game::position_hash(&target)],
            )
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(target));
    req.order = GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Descending,
    };
    req.limit = 1;
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(2));
    assert_eq!(hits(&events).len(), 1);
}

fn position_after(movetext: &str) -> shakmaty::Chess {
    let tree = kingfisher_domain::parse_pgn::parse_game(movetext).tree;
    let id = tree.main_line().last().unwrap();
    tree.node(id).unwrap().position().clone()
}

#[test]
fn frequent_exact_position_pages_and_counts_every_game() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("frequent-exact.duckdb");
    let games: Vec<String> = (0..24)
        .map(|index| {
            let moves = if index % 3 == 0 {
                "1. e4 *"
            } else {
                "1. e4 e5 *"
            };
            format!(
                "[White \"P{index}\"]\n[WhiteElo \"{} \"]\n\n{moves}",
                2000 + index
            )
        })
        .collect();
    let refs: Vec<&str> = games.iter().map(String::as_str).collect();
    create_games(&db, &refs, true);
    let search = super::search_database::open_search(&db).unwrap();
    let target = position_after("1. e4 *");
    for sort in [GameSort::Id, GameSort::WhiteElo] {
        let mut req = request(&db);
        req.condition = Some(BoardCondition::Exact(target.clone()));
        req.order = GameOrder {
            sort,
            direction: SortDirection::Descending,
        };
        let (total, rows) = walk_all_pages_with(&search, &req, 7);
        assert_eq!(total, Some(24));
        assert_eq!(rows.len(), 24);
        let unique: std::collections::HashSet<_> = rows.iter().map(|row| row.id).collect();
        assert_eq!(unique.len(), 24);
        assert!(rows.iter().all(|row| row.matched_ply == Some(1)));
    }
}

#[test]
fn exact_frequent_hits_arrive_before_counting_and_progress_cancels() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("cancel-exact-count.duckdb");
    let games: Vec<String> = (0..48)
        .map(|index| format!("[White \"P{index}\"]\n\n1. e4 *"))
        .collect();
    let refs: Vec<&str> = games.iter().map(String::as_str).collect();
    create_games(&db, &refs, true);
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(position_after("1. e4 *")));
    req.limit = 1;
    let cancel = Cancel::new();
    let mut saw_hits = false;
    let mut saw_progress = false;
    let outcome = DuckDbFinder::new().find_games(FindGamesJob {
        request: &req,
        cancel: &cancel,
        on_event: &mut |event| match event {
            FindGamesEvent::Hits(_) => saw_hits = true,
            FindGamesEvent::Progress(_) => {
                saw_progress = true;
                cancel.cancel();
            }
            FindGamesEvent::Count(_) => {}
        },
    });
    assert!(saw_hits);
    assert!(saw_progress);
    assert_eq!(outcome, Err(FindGamesError::Cancelled));
}

#[cfg(target_os = "linux")]
#[test]
fn search_releases_database_file_handles() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("released.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 *"], false);
    let req = request(&db);
    run_find(&req, &Cancel::new()).unwrap();
    let canonical = std::fs::canonicalize(&db).unwrap();
    let prefix = canonical.as_os_str().as_encoded_bytes();
    let open = std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
        .filter(|link| link.as_os_str().as_encoded_bytes().starts_with(prefix))
        .count();
    assert_eq!(open, 0);
}

#[test]
fn sorted_condition_grows_key_batches_and_counts_only_the_first_page() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("sparse-sorted-condition.duckdb");
    let games: Vec<String> = (0..20)
        .map(|index| {
            let movetext = if index == 0 || index == 9 {
                "1. e4 *"
            } else {
                "1. d4 *"
            };
            format!("[White \"P{index}\"]\n[Date \"2024.01.01\"]\n[Result \"*\"]\n\n{movetext}")
        })
        .collect();
    let refs: Vec<&str> = games.iter().map(String::as_str).collect();
    create_games(&db, &refs, false);
    let pieces = kingfisher_app::filter_games::PiecesCondition {
        occupied: vec![kingfisher_app::filter_games::PieceOnSquare {
            square: shakmaty::Square::E4,
            piece: Some(shakmaty::Piece {
                color: shakmaty::Color::White,
                role: shakmaty::Role::Pawn,
            }),
        }],
        empty: Vec::new(),
    };
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Pieces(pieces));
    req.order = GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Descending,
    };
    req.limit = 2;
    let (first, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(first.total, Some(2));
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(10), GameId(1)]
    );
    req.after = first.next;
    let (second, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.total, None);
    assert!(hits(&events).is_empty());
    assert!(second.next.is_none());
}

#[test]
fn id_condition_cursor_bounds_handle_beginning_end_and_large_ids() {
    let db = shared_simple_db().to_path_buf();
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Pieces(Default::default()));
    req.order = GameOrder {
        sort: GameSort::Id,
        direction: SortDirection::Descending,
    };
    req.after = Some(GameCursor {
        sort_key: 0,
        id: GameId(0),
    });
    let (start, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(start.total, None);
    assert!(hits(&events).is_empty());
    req.after = Some(GameCursor {
        sort_key: i64::from(u32::MAX) + 1,
        id: GameId(u64::from(u32::MAX) + 1),
    });
    let (large, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(large.total, None);
    assert_eq!(hits(&events)[0].id, GameId(1));
}

#[test]
fn exact_general_pages_stop_when_the_page_is_full() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("exact-pages.duckdb");
    create_games(
        &db,
        &[
            "[White \"A\"]\n\n1. e4 *",
            "[White \"B\"]\n\n1. e4 *",
            "[White \"C\"]\n\n1. e4 *",
        ],
        true,
    );
    let target = kingfisher_domain::parse_pgn::parse_game("1. e4 *")
        .tree
        .main_line()
        .nth(1)
        .map(|id| {
            kingfisher_domain::parse_pgn::parse_game("1. e4 *")
                .tree
                .node(id)
                .unwrap()
                .position()
                .clone()
        })
        .unwrap();
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(target));
    req.limit = 1;
    let (first, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(first.total, Some(3));
    assert_eq!(hits(&events)[0].id, GameId(3));
    req.after = first.next;
    let (second, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.total, None);
    assert_eq!(hits(&events)[0].id, GameId(2));
    req.after = second.next;
    let (third, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(third.total, None);
    assert_eq!(hits(&events)[0].id, GameId(1));
    req.after = third.next;
    let (fourth, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(fourth.total, None);
    assert!(hits(&events).is_empty());
    assert!(fourth.next.is_none());
}

#[test]
fn damaged_exact_candidates_are_reported_by_replay() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("damaged-exact.duckdb");
    create_games(&db, &["[White \"A\"]\n\n1. e4 e5 *"], true);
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
    let target = kingfisher_domain::parse_pgn::parse_game("1. e4 e5 *")
        .tree
        .main_line()
        .nth(2)
        .map(|id| {
            kingfisher_domain::parse_pgn::parse_game("1. e4 e5 *")
                .tree
                .node(id)
                .unwrap()
                .position()
                .clone()
        })
        .unwrap();
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(target));
    assert!(matches!(
        run_find(&req, &Cancel::new()),
        Err(FindGamesError::DatabaseFailed(_))
    ));
}

fn walk_all_pages(
    base: &FindGamesRequest,
    limit: usize,
) -> (Option<u64>, Vec<kingfisher_app::find_games::GameRow>) {
    let mut rows = Vec::new();
    let mut after = None;
    let mut first_total = None;
    let mut pages = 0usize;
    loop {
        let mut req = base.clone();
        req.limit = limit;
        req.after = after;
        let (result, events) = run_find(&req, &Cancel::new()).unwrap();
        if pages == 0 {
            first_total = result.total;
            assert!(result.total.is_some());
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, FindGamesEvent::Count(_)))
            );
        } else {
            assert_eq!(result.total, None);
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, FindGamesEvent::Count(_)))
            );
        }
        let page = hits(&events);
        assert_eq!(page.len(), result.returned);
        rows.extend(page);
        after = result.next;
        pages += 1;
        if after.is_none() {
            break;
        }
        assert!(pages < 10_000);
    }
    (first_total, rows)
}

fn walk_all_pages_with(
    search: &super::search_database::SearchDatabase,
    base: &FindGamesRequest,
    limit: usize,
) -> (Option<u64>, Vec<kingfisher_app::find_games::GameRow>) {
    let mut rows = Vec::new();
    let mut after = None;
    let mut first_total = None;
    let mut pages = 0usize;
    loop {
        let mut req = base.clone();
        req.limit = limit;
        req.after = after;
        let (result, events) = run_find_with_search(search, &req, &Cancel::new()).unwrap();
        if pages == 0 {
            first_total = result.total;
            assert!(result.total.is_some());
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, FindGamesEvent::Count(_)))
            );
        } else {
            assert_eq!(result.total, None);
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, FindGamesEvent::Count(_)))
            );
        }
        let page = hits(&events);
        assert_eq!(page.len(), result.returned);
        rows.extend(page);
        after = result.next;
        pages += 1;
        if after.is_none() {
            break;
        }
        assert!(pages < 10_000);
    }
    (first_total, rows)
}

fn all_orders() -> Vec<GameOrder> {
    let sorts = [
        GameSort::Id,
        GameSort::Date,
        GameSort::WhiteElo,
        GameSort::BlackElo,
        GameSort::AverageElo,
        GameSort::PlyCount,
    ];
    let mut orders = Vec::new();
    for sort in sorts {
        for direction in [SortDirection::Ascending, SortDirection::Descending] {
            orders.push(GameOrder { sort, direction });
        }
    }
    orders
}

fn check_all_page_sizes(
    search: &super::search_database::SearchDatabase,
    db: &Path,
    condition: Option<BoardCondition>,
    order: GameOrder,
) {
    let mut base = request(db);
    base.condition = condition;
    base.order = order;
    let (total, expected) = walk_all_pages_with(search, &base, 1_000);
    assert_eq!(total, Some(32));
    assert_eq!(expected.len(), 32);
    let unique: std::collections::HashSet<_> = expected.iter().map(|row| row.id).collect();
    assert_eq!(unique.len(), 32);
    for limit in [1, 7, 100, 1_000] {
        let (page_total, walked) = walk_all_pages_with(search, &base, limit);
        assert_eq!(page_total, Some(32));
        assert_eq!(walked, expected, "limit {limit} order {:?}", order);
    }
}

#[test]
fn walking_all_pages_matches_one_large_page_for_every_order() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("page-walk.duckdb");
    let games: Vec<String> = (0..32)
        .map(|index| {
            format!(
                "[White \"P{index}\"]\n[Black \"Q\"]\n[WhiteElo \"2000\"]\n[BlackElo \"2000\"]\n[Date \"2024.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 *"
            )
        })
        .collect();
    let refs: Vec<&str> = games.iter().map(String::as_str).collect();
    create_games(&db, &refs, false);
    let conditions = [None, Some(BoardCondition::Pieces(Default::default()))];
    let mut combos = Vec::new();
    for condition in conditions {
        for order in all_orders() {
            combos.push((condition.clone(), order));
        }
    }
    std::thread::scope(|scope| {
        for (condition, order) in combos {
            let db = db.clone();
            scope.spawn(move || {
                let search = super::search_database::open_search(&db).unwrap();
                check_all_page_sizes(&search, &db, condition, order);
            });
        }
    });
}

fn check_page_hundred(
    search: &super::search_database::SearchDatabase,
    db: &Path,
    order: GameOrder,
) {
    let mut base = request(db);
    base.order = order;
    let (total, expected) = walk_all_pages_with(search, &base, 1_000);
    assert_eq!(total, Some(105));
    let (page_total, walked) = walk_all_pages_with(search, &base, 100);
    assert_eq!(page_total, Some(105));
    assert_eq!(walked, expected, "order {order:?}");
}

#[test]
fn page_size_one_hundred_walks_more_than_one_page_for_every_order() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("page-hundred.duckdb");
    let games: Vec<String> = (0..105)
        .map(|index| {
            format!(
                "[White \"P{index}\"]\n[Black \"Q\"]\n[WhiteElo \"2000\"]\n[BlackElo \"2000\"]\n[Date \"2024.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 *"
            )
        })
        .collect();
    let refs: Vec<&str> = games.iter().map(String::as_str).collect();
    create_games(&db, &refs, false);
    std::thread::scope(|scope| {
        for order in all_orders() {
            let db = db.clone();
            scope.spawn(move || {
                let search = super::search_database::open_search(&db).unwrap();
                check_page_hundred(&search, &db, order);
            });
        }
    });
}

fn check_random_exact_case(
    search: &super::search_database::SearchDatabase,
    db: &Path,
    trees: &[kingfisher_domain::game_tree::GameTree],
    target: &shakmaty::Chess,
    filter: &GameFilter,
) {
    for order in all_orders() {
        let mut filter_req = request(db);
        filter_req.filter = filter.clone();
        filter_req.order = order;
        filter_req.limit = 1_000;
        let (_, all_events) = run_find_with_search(search, &filter_req, &Cancel::new()).unwrap();
        let mut expected = Vec::new();
        for mut row in hits(&all_events) {
            let tree = &trees[row.id.0 as usize - 1];
            let matched = tree.main_line().enumerate().find_map(|(ply, id)| {
                (tree.node(id).unwrap().position() == target).then_some(ply as u32)
            });
            if let Some(ply) = matched {
                row.matched_ply = Some(ply);
                expected.push(row);
            }
        }
        let mut req = request(db);
        req.filter = filter.clone();
        req.order = order;
        req.condition = Some(BoardCondition::Exact(target.clone()));
        let (total, walked) = walk_all_pages_with(search, &req, 7);
        assert_eq!(total, Some(expected.len() as u64));
        assert_eq!(walked, expected, "target {target:?} order {order:?}");
    }
}

#[test]
fn exact_condition_matches_replay_for_random_games_filters_and_orders() {
    use shakmaty::Position;
    use shakmaty::san::SanPlus;

    struct TestRng(u64);

    impl TestRng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 16
        }

        fn range(&mut self, bounds: std::ops::Range<usize>) -> usize {
            bounds.start + (self.next() as usize % (bounds.end - bounds.start))
        }
    }

    let mut rng = TestRng(0xe7ac_7ed1_1234_5678);
    let mut pgns = Vec::new();
    let mut game_positions = Vec::new();
    for index in 0..32 {
        let mut position = shakmaty::Chess::new();
        let plies = rng.range(5..16);
        let mut positions = vec![position.clone()];
        let mut movetext = String::new();
        for ply in 0..plies {
            let legal = position.legal_moves();
            let mv = legal[rng.range(0..legal.len())];
            let san = SanPlus::from_move(position.clone(), mv);
            if ply % 2 == 0 {
                movetext.push_str(&format!("{}. ", ply / 2 + 1));
            }
            movetext.push_str(&format!("{san} "));
            position.play_unchecked(mv);
            positions.push(position.clone());
        }
        game_positions.push(positions);
        movetext.push('*');
        let rating = rng.range(2000..2400);
        let day = rng.range(1..29);
        pgns.push(format!(
            "[White \"W{index}\"]\n[Black \"B{}\"]\n[WhiteElo \"{rating}\"]\n[BlackElo \"{}\"]\n[Date \"2024.01.{day:02}\"]\n[Result \"*\"]\n\n{movetext}",
            index % 4,
            rng.range(1800..2300)
        ));
    }
    let refs: Vec<&str> = pgns.iter().map(String::as_str).collect();
    let dir = tempdir().unwrap();
    let db = dir.path().join("random-exact.duckdb");
    create_games(&db, &refs, true);
    let trees: Vec<_> = pgns
        .iter()
        .map(|pgn| kingfisher_domain::parse_pgn::parse_game(pgn).tree)
        .collect();
    let mut targets: Vec<shakmaty::Chess> = vec![shakmaty::Chess::new()];
    for _ in 0..4 {
        let index = rng.range(0..game_positions.len());
        let positions = &game_positions[index];
        targets.push(positions[rng.range(1..positions.len())].clone());
    }
    let mut filter = GameFilter::default();
    filter.min_plies = Some(6);
    filter.max_plies = Some(13);
    filter.date_from = Some(PartialDate::parse("2024.01.05").unwrap());
    filter.date_to = Some(PartialDate::parse("2024.01.25").unwrap());
    let filters = [GameFilter::default(), filter];
    let mut tasks = Vec::new();
    for target in &targets {
        for filter in &filters {
            tasks.push((target, filter));
        }
    }
    std::thread::scope(|scope| {
        for (target, filter) in tasks {
            let db = db.clone();
            let trees = &trees;
            scope.spawn(move || {
                let search = super::search_database::open_search(&db).unwrap();
                check_random_exact_case(&search, &db, trees, target, filter);
            });
        }
    });
}

#[test]
fn exact_start_merges_standard_and_nonstandard_games_and_skips_corrupt_candidates() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("exact-start.duckdb");
    let standard_one = "[White \"A\"]\n[Date \"2024.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 *";
    let standard_two = "[White \"B\"]\n[Date \"2024.01.02\"]\n[Result \"0-1\"]\n\n1. d4 d5 *";
    let reaches_start = "[White \"C\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1\"]\n[Date \"2024.01.03\"]\n[Result \"1/2-1/2\"]\n\n1... -- e5 *";
    let standard_three = "[White \"D\"]\n[Date \"2024.01.04\"]\n[Result \"*\"]\n\n1. Nf3 Nf6 *";
    create_games(
        &db,
        &[standard_one, standard_two, reaches_start, standard_three],
        true,
    );
    let mut req = request(&db);
    req.condition = Some(BoardCondition::Exact(shakmaty::Chess::new()));
    req.order = GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Descending,
    };
    req.limit = 2;
    let (first, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(first.total, Some(4));
    let first_rows = hits(&events);
    assert_eq!(
        first_rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(4), GameId(3)]
    );
    assert_eq!(first_rows[0].matched_ply, Some(0));
    assert_eq!(first_rows[1].matched_ply, Some(1));
    req.after = first.next;
    let (second, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(second.total, None);
    assert_eq!(
        hits(&events).iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(2), GameId(1)]
    );

    let mut ascending = request(&db);
    ascending.condition = Some(BoardCondition::Exact(shakmaty::Chess::new()));
    ascending.order = GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Ascending,
    };
    let (total, rows) = walk_all_pages(&ascending, 1);
    assert_eq!(total, Some(4));
    assert_eq!(
        rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        [GameId(1), GameId(2), GameId(3), GameId(4)]
    );
    assert_eq!(
        rows.iter().map(|row| row.matched_ply).collect::<Vec<_>>(),
        [Some(0), Some(0), Some(1), Some(0)]
    );

    let mut nonstandard_only = request(&db);
    nonstandard_only.condition = Some(BoardCondition::Exact(shakmaty::Chess::new()));
    nonstandard_only.filter.date_from = Some(PartialDate::parse("2024.01.03").unwrap());
    nonstandard_only.filter.date_to = Some(PartialDate::parse("2024.01.03").unwrap());
    nonstandard_only.limit = 1;
    let (total, rows) = walk_all_pages(&nonstandard_only, 1);
    assert_eq!(total, Some(1));
    assert_eq!(rows[0].id, GameId(3));
    assert_eq!(rows[0].matched_ply, Some(1));

    let target = kingfisher_domain::parse_pgn::parse_game("1. e4 e5 *")
        .tree
        .main_line()
        .nth(2)
        .map(|id| {
            kingfisher_domain::parse_pgn::parse_game("1. e4 e5 *")
                .tree
                .node(id)
                .unwrap()
                .position()
                .clone()
        })
        .unwrap();
    let hash = store_game::position_hash(&target);
    let used_index = dir.path().join("exact-index.duckdb");
    create_games(
        &used_index,
        &[standard_one, standard_two, reaches_start],
        true,
    );
    {
        let connection = Connection::open(&used_index).unwrap();
        connection
            .execute(
                "INSERT INTO positions (hash, next_move, game_id) VALUES (?, 255, 2);",
                params![hash],
            )
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let mut req = request(&used_index);
    req.condition = Some(BoardCondition::Exact(target.clone()));
    let (result, events) = run_find(&req, &Cancel::new()).unwrap();
    assert_eq!(result.total, Some(1));
    assert_eq!(hits(&events)[0].id, GameId(1));

    let behind = dir.path().join("behind-index.duckdb");
    create_games(&behind, &[standard_one, standard_two], false);
    let mut req = request(&behind);
    req.order = GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Ascending,
    };
    req.condition = Some(BoardCondition::Exact(target));
    let (total, rows) = walk_all_pages(&req, 1);
    assert_eq!(total, Some(1));
    assert_eq!(rows[0].id, GameId(1));
    assert_eq!(rows[0].matched_ply, Some(2));
}

#[test]
fn all_found_games_are_collected_in_the_order_of_their_numbers() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("collect.duckdb");
    let pgns = [
        "[White \"A\"]\n\n1. e4 *",
        "[White \"B\"]\n\n1. d4 *",
        "[White \"A\"]\n\n1. e4 e5 *",
        "[White \"A\"]\n\n1. e4 c5 *",
    ];
    create_games(&path, &pgns, true);
    let collect = |request: &FindGamesRequest| {
        let cancel = Cancel::new();
        let job = kingfisher_app::find_games::CollectGamesJob {
            request,
            cancel: &cancel,
        };
        let found = DuckDbFinder::new().collect_games(job).unwrap();
        found.iter().map(|game| game.0).collect::<Vec<_>>()
    };
    // Order, page and cursor of the shown list do not matter.
    let mut shown = request(&path);
    shown.limit = 1;
    shown.after = Some(GameCursor {
        sort_key: 3,
        id: GameId(3),
    });
    assert_eq!(collect(&shown), [1, 2, 3, 4]);
    shown.filter.players = vec![PlayerFilter {
        name: Some("A".into()),
        ..PlayerFilter::default()
    }];
    assert_eq!(collect(&shown), [1, 3, 4]);
    shown.condition = Some(BoardCondition::Exact(position_after("1. e4 *")));
    assert_eq!(collect(&shown), [1, 3, 4]);

    let search = super::search_database::open_search(&path).unwrap();
    let cancel = Cancel::new();
    let job = kingfisher_app::find_games::CollectGamesJob {
        request: &shown,
        cancel: &cancel,
    };
    let page = FindGamesRequest {
        limit: 2,
        after: None,
        order: GameOrder {
            sort: GameSort::Id,
            direction: SortDirection::Ascending,
        },
        ..shown.clone()
    };
    let games = super::collect_games::collect_pages(&search, page, &job).unwrap();
    assert_eq!(games, [1, 3, 4].map(GameId));
    cancel.cancel();
    for condition in [None, shown.condition.clone()] {
        let request = FindGamesRequest {
            condition,
            ..shown.clone()
        };
        let job = kingfisher_app::find_games::CollectGamesJob {
            request: &request,
            cancel: &cancel,
        };
        let stopped = DuckDbFinder::new().collect_games(job);
        assert_eq!(stopped, Err(FindGamesError::Cancelled));
    }
}
