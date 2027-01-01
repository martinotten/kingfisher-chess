//! Filters, one whole game, errors and cancelling.

use super::*;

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
    let search = super::super::search_database::open_search(&db).unwrap();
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
    let mut cancelled = false;
    let mut later = Vec::new();
    let outcome = DuckDbFinder::new().find_games(FindGamesJob {
        request: &req,
        cancel: &cancel,
        on_event: &mut |event| {
            if cancelled {
                later.push(event);
            } else if matches!(event, FindGamesEvent::Progress(_)) {
                cancelled = true;
                cancel.cancel();
            }
        },
    });
    assert!(cancelled);
    assert_eq!(outcome, Err(FindGamesError::Cancelled));
    assert!(later.is_empty(), "work after the cancel: {later:?}");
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
            super::super::search_database::map_open_error(path, &source),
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
    use super::super::query_condition::{
        CandidateRow, ConditionSearch, ReplayFieldsOwned, ScanState, SearchQuery,
    };
    use super::super::query_page::query_count;
    use super::super::search_database::{SearchDatabase, open_search};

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
        super::super::list_players::query_players(&bad_players, &players, &Cancel::new()),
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
        super::super::list_tournaments::query_tournaments(
            &bad_tournaments,
            &tournaments,
            &Cancel::new()
        ),
        Err(FindGamesError::DatabaseFailed(_))
    ));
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

    let search = super::super::search_database::open_search(&path).unwrap();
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
    let games = super::super::collect_games::collect_pages(&search, page, &job).unwrap();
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
