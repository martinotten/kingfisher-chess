//! Filter page benchmark.

use std::path::Path;

use kingfisher_app::filter_games::GameFilter;
use kingfisher_app::find_games::{FindGamesRequest, GameOrder, GameSort, SortDirection};
use kingfisher_domain::game_tree::Outcome;

use super::super::report_target;
use super::{PAGE_MS, page_ms, run_page};

pub(super) fn measure(db: &Path) -> Result<(), String> {
    let request = filter_request(db);
    let timing = run_page(&request)?;
    let page_latency = page_ms(&timing, "filter page")?;
    let count_ms = timing
        .count
        .ok_or_else(|| "filter page emitted no count".to_owned())?
        .as_secs_f64()
        * 1000.0;
    println!(
        "filter page: {page_latency:.1} ms ({} rows), count {count_ms:.1} ms, total {:?}",
        timing.rows, timing.total
    );
    report_target(
        "filter page < 100 ms",
        page_latency < PAGE_MS,
        &format!("{page_latency:.1} ms"),
    );
    Ok(())
}

fn filter_request(db: &Path) -> FindGamesRequest {
    FindGamesRequest {
        database: db.to_path_buf(),
        filter: GameFilter {
            result: Some(Outcome::Draw),
            min_plies: Some(20),
            max_plies: Some(120),
            ..GameFilter::default()
        },
        condition: None,
        order: GameOrder {
            sort: GameSort::Date,
            direction: SortDirection::Descending,
        },
        after: None,
        limit: 100,
    }
}
