//! Opening explorer benchmarks.

use std::path::Path;
use std::time::Instant;

use kingfisher_app::explore_position::{
    ExplorePositionJob, ExplorePositionPort, ExplorePositionRequest,
};
use kingfisher_app::filter_games::GameFilter;
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_duckdb::explore_position::DuckDbExplorer;
use shakmaty::Chess;

use super::super::report_target;
use super::{AFTER_TEN_MS, START_MS};

pub(super) fn measure(db: &Path) -> Result<(), String> {
    let start_ms = explore_once(db, Chess::new(), "start position")?;
    report_target(
        "start position stats < 300 ms",
        start_ms < START_MS,
        &format!("{start_ms:.1} ms"),
    );
    let after_ten = ten_move_position()?;
    let after_ms = explore_once(db, after_ten, "position after ten moves")?;
    report_target(
        "stats after ten moves < 50 ms",
        after_ms < AFTER_TEN_MS,
        &format!("{after_ms:.1} ms"),
    );
    Ok(())
}

pub(super) fn ten_move_position() -> Result<Chess, String> {
    let tree = parse_game(
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 *",
    )
    .tree;
    let last = tree
        .main_line()
        .last()
        .ok_or_else(|| "ten move line has no moves".to_owned())?;
    tree.node(last)
        .map(|node| node.position().clone())
        .ok_or_else(|| "ten move position missing".to_owned())
}

fn explore_once(db: &Path, position: Chess, label: &str) -> Result<f64, String> {
    let request = ExplorePositionRequest {
        database: db.to_path_buf(),
        position,
        filter: GameFilter::default(),
    };
    let started = Instant::now();
    let stats = DuckDbExplorer::new()
        .explore_position(ExplorePositionJob {
            request: &request,
            cancel: &Cancel::new(),
        })
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{label}: {elapsed:.1} ms, total {}, moves {}",
        stats.total,
        stats.moves.len()
    );
    Ok(elapsed)
}
