//! Pages follow each other without gaps or repeats.

use super::*;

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
    let search = super::super::search_database::open_search(&db).unwrap();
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

fn check_all_page_sizes(
    search: &super::super::search_database::SearchDatabase,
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
                let search = super::super::search_database::open_search(&db).unwrap();
                check_all_page_sizes(&search, &db, condition, order);
            });
        }
    });
}

fn check_page_hundred(
    search: &super::super::search_database::SearchDatabase,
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
                let search = super::super::search_database::open_search(&db).unwrap();
                check_page_hundred(&search, &db, order);
            });
        }
    });
}
