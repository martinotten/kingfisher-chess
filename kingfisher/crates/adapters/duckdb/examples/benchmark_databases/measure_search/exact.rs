//! Exact-position read benchmarks through the find games port.

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::filter_games::{BoardCondition, GameFilter};
use kingfisher_app::find_games::{
    FindGamesPort, FindGamesRequest, GameId, GameOrder, LoadGameJob, LoadGameRequest,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::find_games::DuckDbFinder;
use shakmaty::Chess;

use super::super::report_target;
use super::{EXACT_TEN_MS, START_MS, page_ms, run_page};

pub(super) fn measure(db: &Path) -> Result<(), String> {
    let after_ten = super::explore::ten_move_position()?;
    let rare = rare_position(db)?;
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
