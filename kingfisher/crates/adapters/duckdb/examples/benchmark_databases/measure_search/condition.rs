//! Condition replay and cancellation benchmarks.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use kingfisher_app::find_games::{
    FindGamesEvent, FindGamesJob, FindGamesPort, GameOrder, GameSort, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::find_games::DuckDbFinder;

use super::super::report_target;
use super::{CANCEL_MS, CONDITION_SECONDS, FIRST_HIT_MS, condition_request, page_ms, run_page};

pub(super) fn measure(db: &Path) -> Result<(), String> {
    let request = condition_request(db, GameOrder::default(), None);
    let started = Instant::now();
    let mut first_hit = None;
    let mut progress_seen = false;
    let result = DuckDbFinder::new()
        .find_games(FindGamesJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut |event| {
                record_condition_event(&event, started, &mut first_hit, &mut progress_seen)
            },
        })
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed();
    let first = first_hit.ok_or_else(|| "condition emitted no hits".to_owned())?;
    println!(
        "condition over all games: {:.0} ms, first hits {:.1} ms, matched {:?}, progress {progress_seen}",
        elapsed.as_secs_f64() * 1000.0,
        first.as_secs_f64() * 1000.0,
        result.total
    );
    report_target(
        "condition over all games < 5 s",
        elapsed.as_secs_f64() < CONDITION_SECONDS,
        &format!("{:.3} s", elapsed.as_secs_f64()),
    );
    report_target(
        "condition first hits < 300 ms",
        first.as_secs_f64() * 1000.0 < FIRST_HIT_MS,
        &format!("{:.1} ms", first.as_secs_f64() * 1000.0),
    );
    report_target(
        "condition reports progress",
        progress_seen,
        &format!("{progress_seen}"),
    );
    Ok(())
}

pub(super) fn measure_sorted_date_and_pages(db: &Path) -> Result<(), String> {
    let order = GameOrder {
        sort: GameSort::Date,
        direction: SortDirection::Descending,
    };
    let mut after = None;
    for page_number in 1..=50 {
        let request = condition_request(db, order, after);
        let timing = run_page(&request)?;
        if page_number == 1 {
            let first_hits = page_ms(&timing, "condition sorted by date")?;
            println!(
                "condition sorted by date: first hits {first_hits:.1} ms, count_at {:.1} ms, elapsed {:.1} ms, rows {}, total {:?}, progress {}",
                timing
                    .count
                    .map_or(0.0, |value| value.as_secs_f64() * 1000.0),
                timing.elapsed.as_secs_f64() * 1000.0,
                timing.rows,
                timing.total,
                timing.progress
            );
            report_target(
                "condition sorted by date first hits < 300 ms",
                first_hits < FIRST_HIT_MS,
                &format!("{first_hits:.1} ms"),
            );
            report_target(
                "condition sorted by date over all games < 5 s",
                timing.elapsed.as_secs_f64() < CONDITION_SECONDS,
                &format!("{:.3} s", timing.elapsed.as_secs_f64()),
            );
        } else if page_number == 2 || page_number == 50 {
            let page_ms = page_ms(&timing, "condition page")?;
            println!(
                "condition page {page_number}: page {page_ms:.1} ms, elapsed {:.1} ms, rows {}, total {:?}",
                timing.elapsed.as_secs_f64() * 1000.0,
                timing.rows,
                timing.total
            );
        }
        after = timing.next;
        if after.is_none() {
            break;
        }
    }
    Ok(())
}

fn record_condition_event(
    event: &FindGamesEvent,
    started: Instant,
    first_hit: &mut Option<Duration>,
    progress_seen: &mut bool,
) {
    match event {
        FindGamesEvent::Hits(rows) if !rows.is_empty() && first_hit.is_none() => {
            *first_hit = Some(started.elapsed());
        }
        FindGamesEvent::Progress(_) => *progress_seen = true,
        _ => {}
    }
}

pub(super) fn measure_cancel(db: &Path) -> Result<(), String> {
    let request = condition_request(db, GameOrder::default(), None);
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let (sender, receiver) = mpsc::sync_channel(1);
    let handle = std::thread::spawn(move || {
        let mut sent = false;
        DuckDbFinder::new().find_games(FindGamesJob {
            request: &request,
            cancel: &worker_cancel,
            on_event: &mut |event| {
                if !sent && matches!(event, FindGamesEvent::Progress(_)) {
                    sent = true;
                    let _ignored = sender.send(());
                }
            },
        })
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "condition search did not report progress".to_owned())?;
    let started = Instant::now();
    cancel.cancel();
    let result = handle
        .join()
        .map_err(|_| "condition thread panicked".to_owned())?;
    let latency = started.elapsed().as_secs_f64() * 1000.0;
    let cancelled = matches!(
        result,
        Err(kingfisher_app::find_games::FindGamesError::Cancelled)
    );
    println!("cancel latency: {latency:.1} ms, cancelled {cancelled}");
    report_target(
        "cancel < 100 ms",
        cancelled && latency < CANCEL_MS,
        &format!("{latency:.1} ms"),
    );
    Ok(())
}
