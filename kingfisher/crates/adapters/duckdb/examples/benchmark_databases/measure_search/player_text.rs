//! Player-name and free-text search benchmarks.

use std::path::Path;
use std::time::{Duration, Instant};

use kingfisher_app::filter_games::{GameFilter, PlayerFilter};
use kingfisher_app::find_games::{
    FindGamesJob, FindGamesPort, FindGamesRequest, GameOrder, GameSort, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::find_games::DuckDbFinder;

use super::super::report_target;
use super::{CANCEL_MS, PAGE_MS, TEXT_MS, page_ms, run_page};

pub(super) fn measure(db: &Path) -> Result<(), String> {
    let player = player_text_request(db, player_filter("german11"));
    let timing = run_page(&player)?;
    let page_latency = page_ms(&timing, "player name")?;
    println!(
        "player name: page {page_latency:.1} ms, count_at {:.1} ms, elapsed {:.1} ms, rows {}, total {:?}",
        timing
            .count
            .map_or(0.0, |value| value.as_secs_f64() * 1000.0),
        timing.elapsed.as_secs_f64() * 1000.0,
        timing.rows,
        timing.total
    );
    report_target(
        "player name page < 100 ms",
        page_latency < PAGE_MS,
        &format!("{page_latency:.1} ms"),
    );
    let text = player_text_request(db, text_filter("e4"));
    let timing = run_page(&text)?;
    let page_latency = page_ms(&timing, "text search")?;
    println!(
        "text search: page {page_latency:.1} ms, count_at {:.1} ms, elapsed {:.1} ms, rows {}, total {:?}",
        timing
            .count
            .map_or(0.0, |value| value.as_secs_f64() * 1000.0),
        timing.elapsed.as_secs_f64() * 1000.0,
        timing.rows,
        timing.total
    );
    report_target(
        "text search page < 1 s",
        page_latency < TEXT_MS,
        &format!("{page_latency:.1} ms"),
    );
    Ok(())
}

pub(super) fn measure_text_cancel(db: &Path) -> Result<(), String> {
    let request = player_text_request(db, text_filter("e4"));
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let handle = std::thread::spawn(move || {
        DuckDbFinder::new().find_games(FindGamesJob {
            request: &request,
            cancel: &worker_cancel,
            on_event: &mut |_| {},
        })
    });
    std::thread::sleep(Duration::from_millis(10));
    let started = Instant::now();
    cancel.cancel();
    let result = handle
        .join()
        .map_err(|_| "text search thread panicked".to_owned())?;
    let latency = started.elapsed().as_secs_f64() * 1000.0;
    let cancelled = matches!(
        result,
        Err(kingfisher_app::find_games::FindGamesError::Cancelled)
    );
    println!("text cancel latency: {latency:.1} ms, cancelled {cancelled}");
    report_target(
        "text cancel < 100 ms",
        cancelled && latency < CANCEL_MS,
        &format!("{latency:.1} ms"),
    );
    Ok(())
}

fn player_filter(name: &str) -> GameFilter {
    GameFilter {
        players: vec![PlayerFilter {
            name: Some(name.to_owned()),
            ..PlayerFilter::default()
        }],
        ..GameFilter::default()
    }
}

fn text_filter(text: &str) -> GameFilter {
    GameFilter {
        text: Some(text.to_owned()),
        ..GameFilter::default()
    }
}

fn player_text_request(db: &Path, filter: GameFilter) -> FindGamesRequest {
    FindGamesRequest {
        database: db.to_path_buf(),
        filter,
        condition: None,
        order: GameOrder {
            sort: GameSort::Date,
            direction: SortDirection::Descending,
        },
        after: None,
        limit: 100,
    }
}
