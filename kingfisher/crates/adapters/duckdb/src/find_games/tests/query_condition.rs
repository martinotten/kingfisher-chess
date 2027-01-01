//! Games that reach a position with given pieces.

use super::*;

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
