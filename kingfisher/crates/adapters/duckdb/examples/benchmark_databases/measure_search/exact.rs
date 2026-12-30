//! Exact-position read benchmarks through the find games port.

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::filter_games::{BoardCondition, GameFilter};
use kingfisher_app::find_games::{
    FindGamesPort, FindGamesRequest, GameId, GameOrder, GameSort, LoadGameJob, LoadGameRequest,
    SortDirection,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::find_games::DuckDbFinder;
use shakmaty::Chess;

use super::super::report_target;
use super::{EXACT_TEN_MS, START_MS, page_ms, run_page};

pub(super) fn measure(db: &Path) -> Result<(), String> {
    let after_ten = super::explore::ten_move_position()?;
    let rare = rare_position(db)?;
    measure_common(db)?;
    for (label, position, target_ms) in [
        ("exact start", Chess::new(), START_MS),
        ("exact after ten moves", after_ten, EXACT_TEN_MS),
        ("exact rare", rare, EXACT_TEN_MS),
    ] {
        let request = exact_request(db, position);
        let timing = run_page(&request)?;
        let page_ms = page_ms(&timing, label)?;
        println!(
            "{label}: page {page_ms:.1} ms, count_at {:.1} ms, elapsed {:.1} ms, rows {}, total {:?}",
            timing
                .count
                .map_or(0.0, |value| value.as_secs_f64() * 1000.0),
            timing.elapsed.as_secs_f64() * 1000.0,
            timing.rows,
            timing.total
        );
        report_target(
            &format!("{label} page < {target_ms:.0} ms"),
            page_ms < target_ms,
            &format!("{page_ms:.1} ms"),
        );
    }
    Ok(())
}

fn measure_common(db: &Path) -> Result<(), String> {
    let after_e4 = position_after("1. e4 *")?;
    let after_e4_e5 = position_after("1. e4 e5 *")?;
    for (label, position) in [("1. e4", after_e4), ("1. e4 e5", after_e4_e5)] {
        for sort in [GameSort::Id, GameSort::WhiteElo] {
            let mut request = exact_request(db, position.clone());
            request.order = GameOrder {
                sort,
                direction: SortDirection::Descending,
            };
            let first = run_page(&request)?;
            let first_ms = page_ms(&first, label)?;
            request.after = first.next;
            let second = run_page(&request)?;
            let second_ms = page_ms(&second, label)?;
            println!(
                "exact {label} {sort:?}: page1 full {first_ms:.1} ms, page2 full {second_ms:.1} ms, page1 elapsed {:.1} ms, total {:?}, rows {}",
                first.elapsed.as_secs_f64() * 1000.0,
                first.total,
                first.rows
            );
            report_target(
                &format!("exact {label} {sort:?} page1 full < 100 ms"),
                first_ms < EXACT_TEN_MS,
                &format!("{first_ms:.1} ms"),
            );
            report_target(
                &format!("exact {label} {sort:?} page2 full < 100 ms"),
                second_ms < EXACT_TEN_MS,
                &format!("{second_ms:.1} ms"),
            );
        }
    }
    Ok(())
}

fn position_after(movetext: &str) -> Result<Chess, String> {
    let tree = kingfisher_domain::parse_pgn::parse_game(movetext).tree;
    let id = tree
        .main_line()
        .last()
        .ok_or_else(|| "benchmark line has no moves".to_owned())?;
    tree.node(id)
        .map(|node| node.position().clone())
        .ok_or_else(|| "benchmark position missing".to_owned())
}

fn exact_request(db: &Path, position: Chess) -> FindGamesRequest {
    FindGamesRequest {
        database: db.to_path_buf(),
        filter: GameFilter::default(),
        condition: Some(BoardCondition::Exact(position)),
        order: GameOrder::default(),
        after: None,
        limit: 100,
    }
}

fn rare_position(db: &Path) -> Result<Chess, String> {
    let connection = Connection::open(db).map_err(|error| error.to_string())?;
    let id: i64 = connection
        .query_row(
            "SELECT CAST(id AS BIGINT) FROM games ORDER BY ply_count DESC LIMIT 1;",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let game_id = GameId(u64::try_from(id).map_err(|error| error.to_string())?);
    let request = LoadGameRequest {
        database: db.to_path_buf(),
        id: game_id,
    };
    let tree = DuckDbFinder::new()
        .load_game(LoadGameJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .map_err(|error| error.to_string())?;
    let node_id = tree
        .main_line()
        .nth(60)
        .or_else(|| tree.main_line().last())
        .ok_or_else(|| "rare position has no moves".to_owned())?;
    tree.node(node_id)
        .map(|node| node.position().clone())
        .ok_or_else(|| "rare position missing".to_owned())
}
