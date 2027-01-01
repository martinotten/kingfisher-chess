//! Games that reach exactly one position.

use super::*;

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
    let search = super::super::search_database::open_search(&db).unwrap();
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

fn check_random_exact_case(
    search: &super::super::search_database::SearchDatabase,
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
                let search = super::super::search_database::open_search(&db).unwrap();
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
