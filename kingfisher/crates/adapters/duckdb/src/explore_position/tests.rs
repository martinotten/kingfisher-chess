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
use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionJob, ExplorePositionPort, ExplorePositionRequest,
};
use kingfisher_app::filter_games::{GameFilter, PlayerColour, PlayerFilter};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::{parse_game, parse_pgn};
use shakmaty::Chess;
use tempfile::tempdir;

use super::DuckDbExplorer;
use crate::open_database::{OpenError, store_schema};
use crate::store_game::{self, StoredGame, StoredRow};

const FIRST_GAME: &str = "[White \"A\"]\n[Black \"B\"]\n[WhiteElo \"2000\"]\n[BlackElo \"1800\"]\n[Date \"2024.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0";
const SECOND_GAME: &str = "[White \"C\"]\n[Black \"D\"]\n[WhiteElo \"2200\"]\n[BlackElo \"2100\"]\n[Date \"2023.05.06\"]\n[Result \"0-1\"]\n\n1. e4 c5 0-1";
const FEN_GAME: &str = "[White \"E\"]\n[Black \"F\"]\n[WhiteElo \"2400\"]\n[Date \"2022.??.??\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n[Result \"1/2-1/2\"]\n\n1... e5 1/2-1/2";
const REPEAT_GAME: &str = "[White \"G\"]\n[Black \"H\"]\n[Date \"2021.02.03\"]\n[Result \"*\"]\n\n1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 *";
const CHESS960_GAME: &str = "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n\n1. e4 *";

fn create_games(path: &Path, pgns: &[&str], with_index: bool) -> Vec<StoredGame> {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, "Explore", "").unwrap();
    let mut appender = store_schema::game_appender(&connection).unwrap();
    let stored_games: Vec<StoredGame> = parse_pgn(&pgns.join("\n\n"))
        .into_iter()
        .map(|parsed| store_game::encode_parsed_tree(&parsed.tree).unwrap())
        .collect();
    let mut positions = Vec::new();
    for (index, stored) in stored_games.iter().enumerate() {
        let id = u32::try_from(index + 1).unwrap();
        if with_index {
            for position in stored.positions().unwrap() {
                positions.push((position.hash, position.next_move, id));
            }
        }
        appender
            .append_row(params![
                id,
                stored.fingerprint,
                stored.white.clone(),
                stored.white_rating,
                stored.white_title.clone(),
                stored.black.clone(),
                stored.black_rating,
                stored.black_title.clone(),
                stored.event.clone(),
                stored.site.clone(),
                stored.round.clone(),
                stored.date.clone(),
                stored.date_key,
                stored.result(),
                stored.time_control.clone(),
                stored.ply_count,
                stored.start_fen.clone(),
                stored.moves.clone(),
                stored.tag_names.clone(),
                stored.tag_values.clone(),
                stored.movetext.clone(),
            ])
            .unwrap();
    }
    appender.flush().unwrap();
    drop(appender);
    if with_index {
        let mut pos_appender = store_schema::position_appender_for_test(&connection).unwrap();
        for (hash, next_move, game_id) in positions {
            pos_appender
                .append_row(params![
                    hash,
                    (next_move != 255).then_some(next_move),
                    game_id
                ])
                .unwrap();
        }
        pos_appender.flush().unwrap();
        connection
            .execute(
                "UPDATE db_info SET value = ? WHERE name = 'positions_through_game';",
                params![(stored_games.len()).to_string()],
            )
            .unwrap();
    }
    connection.execute_batch("CHECKPOINT;").unwrap();
    stored_games
}

fn explore(
    path: &Path,
    position: Chess,
    filter: GameFilter,
) -> kingfisher_app::explore_position::PositionStats {
    DuckDbExplorer::new()
        .explore_position(ExplorePositionJob {
            request: &ExplorePositionRequest {
                database: path.to_path_buf(),
                position,
                filter,
            },
            cancel: &Cancel::new(),
        })
        .unwrap()
}

fn position_after(pgn: &str) -> Chess {
    let tree = parse_game(pgn).tree;
    let last = tree.main_line().last().unwrap();
    tree.node(last).unwrap().position().clone()
}

#[test]
fn exact_position_statistics_use_index_and_confirm_candidates() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("explore.duckdb");
    create_games(&db, &[FIRST_GAME, SECOND_GAME, FEN_GAME], true);
    let stats = explore(&db, position_after("1. e4 *"), GameFilter::default());
    assert_eq!(stats.total, 3);
    assert_eq!(stats.moves.len(), 2);
    let e5 = stats.moves.iter().find(|item| item.san == "e5").unwrap();
    assert_eq!(e5.games, 2);
    assert_eq!((e5.white_wins, e5.draws, e5.black_wins), (1, 1, 0));
    assert!((e5.average_rating.unwrap() - (2000.0 + 1800.0 + 2400.0) / 3.0).abs() < 1e-9);
    assert_eq!(e5.last_year, Some(2024));
    let c5 = stats.moves.iter().find(|item| item.san == "c5").unwrap();
    assert_eq!(c5.games, 1);
    assert_eq!(c5.black_wins, 1);

    let start = explore(&db, Chess::new(), GameFilter::default());
    assert_eq!(start.total, 2);
    assert_eq!(start.moves[0].san, "e4");
    assert_eq!(start.moves[0].games, 2);
    assert_eq!(start.moves[0].last_year, Some(2024));

    let mut filter = GameFilter::default();
    filter.result = Some(Outcome::WhiteWins);
    let filtered = explore(&db, position_after("1. e4 *"), filter.clone());
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.moves[0].games, 1);
    let filtered_start = explore(&db, Chess::new(), filter);
    assert_eq!(filtered_start.total, 1);
    assert_eq!(filtered_start.moves[0].san, "e4");
    assert_eq!(filtered_start.moves[0].white_wins, 1);

    let mut player = GameFilter::default();
    player.players.push(PlayerFilter {
        name: Some("A".into()),
        colour: PlayerColour::White,
        rating: None,
    });
    assert_eq!(explore(&db, position_after("1. e4 *"), player).total, 1);

    let mut text = GameFilter::default();
    text.text = Some("c d".into());
    assert_eq!(explore(&db, position_after("1. e4 *"), text).total, 1);
    let mut dates = GameFilter::default();
    dates.date_from = Some(kingfisher_app::filter_games::PartialDate::parse("2024.??.??").unwrap());
    dates.date_to = Some(kingfisher_app::filter_games::PartialDate::parse("2024.??.??").unwrap());
    assert_eq!(explore(&db, position_after("1. e4 *"), dates).total, 1);
}

#[test]
fn collisions_repeated_positions_and_games_behind_the_index_are_handled() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("collision.duckdb");
    create_games(&db, &[FIRST_GAME, SECOND_GAME, FEN_GAME, REPEAT_GAME], true);
    let target = position_after("1. Nf3 Nf6 *");
    let stats = explore(&db, target.clone(), GameFilter::default());
    assert_eq!(stats.total, 1);
    assert_eq!(stats.moves.len(), 1);
    assert_eq!(stats.moves[0].san, "Ng1");
    assert_eq!(stats.moves[0].games, 1);

    let connection = Connection::open(&db).unwrap();
    let e4 = position_after("1. e4 *");
    let hash = store_game::position_hash(&e4);
    let collision_id: u32 = connection
        .query_row("SELECT MAX(id) FROM games;", [], |row| row.get(0))
        .unwrap();
    connection
        .execute(
            "INSERT INTO positions (hash, next_move, game_id) VALUES (?, ?, ?);",
            params![hash, 0_u8, collision_id],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE positions SET next_move = 0 WHERE hash = ? AND game_id = 1;",
            params![hash],
        )
        .unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
    let stats = explore(&db, e4, GameFilter::default());
    assert_eq!(stats.total, 3);
    let e5 = stats.moves.iter().find(|item| item.san == "e5").unwrap();
    assert_eq!(e5.games, 2);

    let no_index = dir.path().join("behind.duckdb");
    create_games(&no_index, &[FIRST_GAME, SECOND_GAME, FEN_GAME], false);
    let stats = explore(&no_index, position_after("1. e4 *"), GameFilter::default());
    assert_eq!(stats.total, 3);
}

#[test]
fn empty_newer_and_chess960_databases_are_searchable() {
    let dir = tempdir().unwrap();
    let empty = dir.path().join("empty.duckdb");
    create_games(&empty, &[], true);
    let stats = explore(&empty, Chess::new(), GameFilter::default());
    assert_eq!(stats.total, 0);
    assert!(stats.moves.is_empty());

    let db = dir.path().join("newer.duckdb");
    create_games(&db, &[FIRST_GAME, CHESS960_GAME], true);
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch(
                "UPDATE db_info SET value = '2' WHERE name = 'format_version'; CHECKPOINT;",
            )
            .unwrap();
    }
    let stats = explore(&db, position_after("1. e4 *"), GameFilter::default());
    assert_eq!(stats.total, 1);
    let start = explore(&db, Chess::new(), GameFilter::default());
    assert_eq!(start.total, 1);
    assert_eq!(start.moves[0].san, "e4");
    let chess960_start = parse_game(CHESS960_GAME).tree.start().position().clone();
    let chess960 = explore(&db, chess960_start, GameFilter::default());
    assert_eq!(chess960.total, 1);
    assert_eq!(chess960.moves[0].san, "e4");
    let outcome = crate::open_database::open_database(&db).unwrap();
    assert!(outcome.database().is_read_only());
}

#[test]
fn a_nonstandard_start_reaching_the_start_is_confirmed_by_replay() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("start-transposition.duckdb");
    let null_start = "[White \"Z\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1\"]\n\n1... -- *";
    create_games(&db, &[FIRST_GAME, null_start], true);
    let stats = explore(&db, Chess::new(), GameFilter::default());
    assert_eq!(stats.total, 2);
    assert_eq!(stats.moves.len(), 1);
    assert_eq!(stats.moves[0].games, 1);
    let no_index = dir.path().join("start-behind.duckdb");
    create_games(&no_index, &[FIRST_GAME, null_start], false);
    assert_eq!(
        explore(&no_index, Chess::new(), GameFilter::default()).total,
        2
    );
}

#[test]
fn a_position_that_never_occurs_has_no_statistics() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("never.duckdb");
    create_games(&db, &[FIRST_GAME, SECOND_GAME], true);
    let target = position_after("1. h3 h6 2. g4 g5 *");
    let stats = explore(&db, target, GameFilter::default());
    assert_eq!(stats.total, 0);
    assert!(stats.moves.is_empty());
}

#[test]
fn exploration_checks_cancellation_and_missing_databases() {
    let dir = tempdir().unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    let request = ExplorePositionRequest {
        database: dir.path().join("missing.duckdb"),
        position: Chess::new(),
        filter: GameFilter::default(),
    };
    assert_eq!(
        DuckDbExplorer::new().explore_position(ExplorePositionJob {
            request: &request,
            cancel: &cancel,
        }),
        Err(ExplorePositionError::Cancelled)
    );
    let db = dir.path().join("cancel.duckdb");
    create_games(&db, &[FIRST_GAME], true);
    let request = ExplorePositionRequest {
        database: db,
        position: Chess::new(),
        filter: GameFilter::default(),
    };
    assert_eq!(
        DuckDbExplorer::new().explore_position(ExplorePositionJob {
            request: &request,
            cancel: &cancel,
        }),
        Err(ExplorePositionError::Cancelled)
    );
    let missing = ExplorePositionRequest {
        database: dir.path().join("missing.duckdb"),
        position: Chess::new(),
        filter: GameFilter::default(),
    };
    assert!(matches!(
        DuckDbExplorer::new().explore_position(ExplorePositionJob {
            request: &missing,
            cancel: &Cancel::new(),
        }),
        Err(ExplorePositionError::DatabaseNotFound(_))
    ));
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
fn open_errors_map_to_each_variant() {
    let path = Path::new("/tmp/explore");
    let cases = [
        (
            OpenError::NotFound(path.to_path_buf()),
            ExplorePositionError::DatabaseNotFound(path.to_path_buf()),
        ),
        (
            OpenError::NotAFile(path.to_path_buf()),
            ExplorePositionError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::NotADatabase(path.to_path_buf()),
            ExplorePositionError::NotADatabase(path.to_path_buf()),
        ),
        (
            OpenError::EmptyFile(path.to_path_buf()),
            ExplorePositionError::EmptyDatabaseFile(path.to_path_buf()),
        ),
        (
            OpenError::OlderFormat(path.to_path_buf()),
            ExplorePositionError::OlderFormat(path.to_path_buf()),
        ),
        (
            OpenError::InvalidFormat(path.to_path_buf()),
            ExplorePositionError::OlderFormat(path.to_path_buf()),
        ),
        (
            OpenError::Locked(path.to_path_buf()),
            ExplorePositionError::Locked(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnlyFolder(path.to_path_buf()),
            ExplorePositionError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::ReadOnly(path.to_path_buf()),
            ExplorePositionError::ReadOnlyFolder(path.to_path_buf()),
        ),
        (
            OpenError::DiskFull(path.to_path_buf()),
            ExplorePositionError::DiskFull(path.to_path_buf()),
        ),
        (
            OpenError::Failed(path.to_path_buf(), "detail".into()),
            ExplorePositionError::DatabaseFailed("detail".into()),
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(
            super::search_database::map_open_error(path, &source),
            expected
        );
    }
}

#[test]
fn damaged_databases_report_search_errors() {
    let dir = tempdir().unwrap();
    let no_games = dir.path().join("no-games.duckdb");
    damaged_database(&no_games, false);
    let request = ExplorePositionRequest {
        database: no_games,
        position: Chess::new(),
        filter: GameFilter::default(),
    };
    assert!(matches!(
        DuckDbExplorer::new().explore_position(ExplorePositionJob {
            request: &request,
            cancel: &Cancel::new(),
        }),
        Err(ExplorePositionError::DatabaseFailed(_))
    ));
    let bad_games = dir.path().join("bad-games.duckdb");
    damaged_database(&bad_games, true);
    let start = ExplorePositionRequest {
        database: bad_games.clone(),
        position: Chess::new(),
        filter: GameFilter::default(),
    };
    assert!(matches!(
        DuckDbExplorer::new().explore_position(ExplorePositionJob {
            request: &start,
            cancel: &Cancel::new(),
        }),
        Err(ExplorePositionError::DatabaseFailed(_))
    ));
    let other = ExplorePositionRequest {
        database: bad_games,
        position: position_after("1. e4 *"),
        filter: GameFilter::default(),
    };
    assert!(matches!(
        DuckDbExplorer::new().explore_position(ExplorePositionJob {
            request: &other,
            cancel: &Cancel::new(),
        }),
        Err(ExplorePositionError::DatabaseFailed(_))
    ));
}

#[test]
fn large_result_sets_stream_in_bounded_chunks_and_sort_ties() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("many.duckdb");
    let games: Vec<String> = (0..600)
        .map(|index| {
            let move_text = if index % 2 == 0 { "e5" } else { "c5" };
            format!(
                "[White \"P{index}\"]\n[Black \"B\"]\n[Date \"2024.01.01\"]\n\n1. e4 {move_text} *"
            )
        })
        .collect();
    let refs: Vec<&str> = games.iter().map(String::as_str).collect();
    create_games(&db, &refs, false);
    let stats = explore(&db, position_after("1. e4 *"), GameFilter::default());
    assert_eq!(stats.total, 600);
    assert_eq!(stats.moves.len(), 2);
    assert_eq!(stats.moves[0].games, 300);
    assert_eq!(stats.moves[1].games, 300);
    assert_eq!(stats.moves[0].san, "c5");
    let start = explore(&db, Chess::new(), GameFilter::default());
    assert_eq!(start.total, 600);
    assert_eq!(start.moves.len(), 1);
    assert_eq!(start.moves[0].games, 600);
    assert_eq!(start.moves[0].san, "e4");
    assert_eq!(start.moves[0].last_year, Some(2024));
    let indexed_db = dir.path().join("many-indexed.duckdb");
    create_games(&indexed_db, &refs[..300], true);
    let indexed = explore(
        &indexed_db,
        position_after("1. e4 *"),
        GameFilter::default(),
    );
    assert_eq!(indexed.total, 300);
    assert_eq!(indexed.moves.len(), 2);
    assert_eq!(indexed.moves[0].games, 150);
}

fn stored_row(pgn: &str) -> StoredRow {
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
fn confirming_chunks_handles_parallel_work_cancellation_and_bad_rows() {
    use super::check_games::{CandidateGame, confirm_chunk};
    let row = stored_row("1. e4 e5 *");
    let chunk: Vec<CandidateGame> = (1..=40)
        .map(|id| CandidateGame {
            id,
            stored: row.clone(),
        })
        .collect();
    let results = confirm_chunk(&chunk, &Chess::new(), &Cancel::new()).unwrap();
    assert_eq!(results.len(), 40);
    assert!(results.iter().all(Option::is_some));
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(
        confirm_chunk(&chunk, &Chess::new(), &cancel),
        Err(ExplorePositionError::Cancelled)
    ));
    let mut bad = stored_row("1. e4 e5 *");
    bad.moves = vec![250];
    let bad_chunk = vec![CandidateGame { id: 1, stored: bad }];
    assert!(matches!(
        confirm_chunk(&bad_chunk, &Chess::new(), &Cancel::new()),
        Err(ExplorePositionError::DatabaseFailed(_))
    ));
}

#[test]
fn direct_queries_report_parameter_errors_and_cancellation() {
    use std::collections::HashSet;

    use super::collect_stats::Accumulator;
    use super::run_explore::ConfirmState;
    use super::scan_start::{IdRange, StartScan};

    let dir = tempdir().unwrap();
    let db = dir.path().join("direct.duckdb");
    create_games(&db, &[FIRST_GAME], true);
    let search = super::search_database::open_search(&db).unwrap();
    let target = position_after("1. e4 *");
    let cancel = Cancel::new();
    let mut accumulator = Accumulator::default();
    let mut state = ConfirmState {
        target: &target,
        cancel: &cancel,
        seen: HashSet::new(),
        accumulator: &mut accumulator,
    };
    let outcome = state.run_query(&search, "SELECT ?;", &[]);
    assert!(matches!(
        outcome,
        Err(ExplorePositionError::DatabaseFailed(_))
    ));
    cancel.cancel();
    let sql = format!(
        "SELECT game_id, {} FROM positions JOIN games ON games.id = positions.game_id WHERE positions.hash = ?;",
        crate::store_game::STORED_ROW_COLUMNS
    );
    let params = [duckdb::types::Value::UInt(store_game::position_hash(
        &target,
    ))];
    assert!(matches!(
        state.run_query(&search, &sql, &params),
        Err(ExplorePositionError::Cancelled)
    ));
    let request = ExplorePositionRequest {
        database: db,
        position: target,
        filter: GameFilter::default(),
    };
    let scan = StartScan {
        request: &request,
        cancel: &cancel,
        fold: kingfisher_app::filter_games::FoldMode::Ascii,
    };
    let outcome = scan.scan_range(
        &search.connection,
        IdRange {
            low_exclusive: None,
            upper: search.cutoff,
        },
        &mut accumulator,
    );
    assert!(matches!(outcome, Err(ExplorePositionError::Cancelled)));
}

#[test]
fn start_scan_uses_workers_only_when_worthwhile() {
    use super::scan_start::use_parallel_start;

    assert!(!use_parallel_start(0, 1_000));
    assert!(!use_parallel_start(1, 1_000));
    assert!(!use_parallel_start(5, 255));
    assert!(use_parallel_start(2, 256));
    assert!(use_parallel_start(5, 257));
}
